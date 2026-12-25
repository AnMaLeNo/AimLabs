//! Le Neural Engine d'un Mac, par Core ML.
//!
//! Core ML ne sait exécuter qu'un modèle à son format : [`package`] l'écrit, le système le compile (30 à 70 ms) et le
//! charge (0,1 à 0,2 s).

mod message;
mod package;

use std::fs;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;

use block2::RcBlock;
use half::f16;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{AnyThread, ClassType};
use objc2_core_foundation::{CFDictionary, CFRetained, CFType, kCFBooleanTrue};
use objc2_core_ml::{
    MLComputePlan, MLComputeUnits, MLDictionaryFeatureProvider, MLFeatureProvider, MLFeatureValue, MLModel,
    MLModelConfiguration, MLMultiArray, MLNeuralEngineComputeDevice, MLOptimizationHints, MLPredictionOptions,
    MLReshapeFrequencyHint, MLSpecializationStrategy,
};
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferCreate, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow,
    CVPixelBufferGetHeight, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress, kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferMetalCompatibilityKey,
    kCVPixelFormatType_32BGRA, kCVPixelFormatType_OneComponent16Half,
};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSObjectProtocol, NSString, NSURL};
use rustix::io::Errno;
use rustix::process::{Pid, test_kill_process};

use super::Runner;
use crate::maps::{CELL, Maps, PLANES, Values};
use crate::plan::Plan;
use crate::weights::Weights;

pub(crate) struct NeuralEngine {
    model: Retained<MLModel>,
    input: Retained<ProtocolObject<dyn MLFeatureProvider>>,
    options: Retained<MLPredictionOptions>,
    /// L'image, que `input` désigne, et la sortie, que `options` désigne : les mêmes tampons d'une image à l'autre.
    image: Pixels,
    output: Pixels,
    grid: usize,
    /// Le modèle écrit et compilé. Core ML peut y revenir : il reste là aussi longtemps que lui.
    _files: Files,
}

// SAFETY : rien de tout cela n'est lié au fil qui l'a créé, et `run` prend `&mut self` : un seul fil s'en sert à la fois.
unsafe impl Send for NeuralEngine {}

impl NeuralEngine {
    pub fn new(plan: &Plan, weights: &[Weights], side: usize) -> Result<Self, String> {
        autoreleasepool(|_| Self::load(plan, weights, side))
    }

    fn load(plan: &Plan, weights: &[Weights], side: usize) -> Result<Self, String> {
        let files = Files::new();
        let package = files.path("modele.mlpackage");
        let output_name = package::write(&package, plan, weights, side);
        let output_name = output_name.map_err(|error| format!("{} : {error}", package.display()))?;
        // La forme asynchrone, que le système préfère, n'apporterait rien : il n'y a rien à faire en attendant.
        #[allow(deprecated)]
        // SAFETY : l'adresse désigne un dossier qui existe.
        let compiled = unsafe { MLModel::compileModelAtURL_error(&address(&package)) }.map_err(explain)?;
        // Core ML le laisse où il veut, sous un nom à lui.
        let place = files.path("modele.mlmodelc");
        let found = compiled.path().ok_or("Core ML ne dit pas où il a compilé le modèle")?.to_string();
        fs::rename(&found, &place).map_err(|error| format!("{found} : {error}"))?;
        let compiled = address(&place);

        // SAFETY : ces objets viennent d'être créés, et leurs réglages sont des constantes du système.
        let configuration = unsafe {
            let hints = MLOptimizationHints::new();
            hints.setSpecializationStrategy(MLSpecializationStrategy::FastPrediction);
            hints.setReshapeFrequency(MLReshapeFrequencyHint::Infrequent);
            let configuration = MLModelConfiguration::new();
            configuration.setComputeUnits(MLComputeUnits::CPUAndNeuralEngine);
            configuration.setOptimizationHints(&hints);
            configuration
        };
        if !runs_on_the_neural_engine(&compiled, &configuration)? {
            return Err("Core ML n'y placerait pas tout le réseau".into());
        }
        // SAFETY : l'adresse est celle que Core ML vient de donner.
        let model = unsafe { MLModel::modelWithContentsOfURL_configuration_error(&compiled, &configuration) };
        let model = model.map_err(explain)?;

        let grid = side / CELL;
        let image = Pixels::new(side, side, kCVPixelFormatType_32BGRA)?;
        let output = Pixels::new(grid, PLANES * grid, kCVPixelFormatType_OneComponent16Half)?;
        // SAFETY : `output` a la hauteur et la largeur que cette forme demande, et vit aussi longtemps que le modèle.
        let (input, options) = unsafe {
            let value = MLFeatureValue::featureValueWithPixelBuffer(&image.buffer);
            let input = MLDictionaryFeatureProvider::initWithDictionary_error(
                MLDictionaryFeatureProvider::alloc(),
                &dictionary(package::INPUT, value.into_super().into_super()),
            );
            let shape = [1, PLANES, grid, grid].map(NSNumber::new_usize);
            let table = MLMultiArray::initWithPixelBuffer_shape(
                MLMultiArray::alloc(),
                &output.buffer,
                &NSArray::from_retained_slice(&shape),
            );
            let options = MLPredictionOptions::new();
            options.setOutputBackings(&dictionary(&output_name, table.into_super().into_super()));
            (input.map_err(explain)?, options)
        };
        Ok(Self { model, input: ProtocolObject::from_retained(input), options, image, output, grid, _files: files })
    }
}

impl Runner for NeuralEngine {
    fn run(&mut self, rgb: &[u8]) -> Result<Maps<'_>, String> {
        self.output.close();
        self.image.paint(rgb)?;
        // SAFETY : l'entrée et la sortie sont les tampons de `self`, à la forme qu'attend le modèle. Le bassin libère ce que
        // Core ML crée pour chaque prédiction : sans lui, la mémoire monterait à chaque image.
        autoreleasepool(|_| unsafe {
            let prediction = self.model.predictionFromFeatures_options_error(&self.input, &self.options);
            prediction.map(drop).map_err(explain)
        })?;
        self.output.open()?;
        Ok(self.output.maps(self.grid))
    }
}

/// Le seul contenu d'un dictionnaire.
fn dictionary(key: &str, value: Retained<AnyObject>) -> Retained<NSDictionary<NSString, AnyObject>> {
    NSDictionary::from_retained_objects(&[&*NSString::from_str(key)], &[value])
}

fn address(path: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

fn explain(error: Retained<NSError>) -> String {
    error.localizedDescription().to_string()
}

/// Un tampon que le Neural Engine lit et écrit sans copie. Le processeur n'y touche qu'entre [`Pixels::open`] et
/// [`Pixels::close`].
struct Pixels {
    buffer: CFRetained<CVPixelBuffer>,
    open: bool,
}

const ANY_ACCESS: CVPixelBufferLockFlags = CVPixelBufferLockFlags(0);

impl Pixels {
    fn new(width: usize, height: usize, format: u32) -> Result<Self, String> {
        let mut created: *mut CVPixelBuffer = std::ptr::null_mut();
        // SAFETY : les clés et les valeurs sont celles que CoreVideo documente ; `created` reçoit un objet dont on devient
        // propriétaire, vérifié non nul.
        unsafe {
            let shared = CFDictionary::<CFType, CFType>::empty();
            let yes = kCFBooleanTrue.ok_or("CoreFoundation n'est pas chargé")?;
            let attributes = CFDictionary::<CFType, CFType>::from_slices(
                &[kCVPixelBufferIOSurfacePropertiesKey.as_ref(), kCVPixelBufferMetalCompatibilityKey.as_ref()],
                &[shared.as_ref(), yes.as_ref()],
            );
            let status = CVPixelBufferCreate(
                None,
                width,
                height,
                format,
                Some(attributes.as_opaque()),
                NonNull::from(&mut created),
            );
            let created =
                NonNull::new(created).ok_or(format!("CoreVideo refuse un tampon de {width} × {height} ({status})"))?;
            Ok(Self { buffer: CFRetained::from_raw(created), open: false })
        }
    }

    fn open(&mut self) -> Result<(), String> {
        // SAFETY : le tampon est valide ; `open` garde le compte des verrous, un seul à la fois.
        let status = unsafe { CVPixelBufferLockBaseAddress(&self.buffer, ANY_ACCESS) };
        self.open = status == 0;
        if self.open { Ok(()) } else { Err(format!("CoreVideo refuse l'accès à un tampon ({status})")) }
    }

    fn close(&mut self) {
        if std::mem::take(&mut self.open) {
            // SAFETY : le tampon est valide, et il a été verrouillé de la même façon.
            unsafe { CVPixelBufferUnlockBaseAddress(&self.buffer, ANY_ACCESS) };
        }
    }

    /// Tous ses octets, et combien en prend une ligne.
    fn bytes(&self) -> (*mut u8, usize, usize) {
        assert!(self.open, "un tampon ne se lit qu'ouvert");
        let start = CVPixelBufferGetBaseAddress(&self.buffer).cast::<u8>();
        let row = CVPixelBufferGetBytesPerRow(&self.buffer);
        (start, row * CVPixelBufferGetHeight(&self.buffer), row)
    }

    /// Y écrit une image carrée, dans l'ordre bleu, vert, rouge, opacité.
    fn paint(&mut self, rgb: &[u8]) -> Result<(), String> {
        self.open()?;
        let (start, count, row) = self.bytes();
        // SAFETY : le tampon est ouvert, ces octets sont à lui, et le `&mut self` assure que rien d'autre n'y touche ; la
        // prédiction précédente, qui le lisait, est finie.
        let bytes = unsafe { std::slice::from_raw_parts_mut(start, count) };
        let side = CVPixelBufferGetWidth(&self.buffer);
        for (row, pixels) in bytes.chunks_exact_mut(row).zip(rgb.chunks_exact(3 * side)) {
            for (to, [red, green, blue]) in row.as_chunks_mut::<4>().0.iter_mut().zip(pixels.as_chunks::<3>().0) {
                *to = [*blue, *green, *red, u8::MAX];
            }
        }
        self.close();
        Ok(())
    }

    /// Les nombres qu'y a écrits le Neural Engine.
    fn maps(&self, grid: usize) -> Maps<'_> {
        let (start, count, row) = self.bytes();
        // SAFETY : le tampon est ouvert et le reste tant que `self` est emprunté, donc aussi longtemps que cette tranche ;
        // CoreVideo aligne ses lignes sur bien plus que deux octets, et tous les bits forment un f16 valable.
        let values = unsafe { std::slice::from_raw_parts(start.cast::<f16>(), count / 2) };
        Maps::new(Values::Halves(values), grid, row / 2)
    }
}

/// Core ML compte exécuter chaque opération du modèle sur le Neural Engine. Sinon il se rabattrait sans le dire sur le
/// processeur.
fn runs_on_the_neural_engine(compiled: &NSURL, configuration: &MLModelConfiguration) -> Result<bool, String> {
    let (sender, receiver) = mpsc::channel();
    let received = RcBlock::new(move |plan: *mut MLComputePlan, error: *mut NSError| {
        // SAFETY : Core ML donne l'un ou l'autre, valide le temps de l'appel ; on en garde une part.
        let plan =
            unsafe { Retained::retain(plan).ok_or_else(|| Retained::retain(error).map_or_else(String::new, explain)) };
        let _ = sender.send(plan);
    });
    // SAFETY : l'adresse désigne un modèle compilé, et le bloc vit jusqu'à la réponse, qu'on attend.
    unsafe { MLComputePlan::loadContentsOfURL_configuration_completionHandler(compiled, configuration, &received) };
    let plan = receiver.recv().map_err(|error| error.to_string())??;
    // SAFETY : simples lectures d'objets que `plan` garde en vie.
    unsafe {
        let program = plan.modelStructure().program().ok_or("Core ML n'a pas compris le modèle")?;
        let main =
            program.functions().objectForKey(&NSString::from_str("main")).ok_or("Core ML n'a pas compris le modèle")?;
        // Une constante n'est exécutée nulle part.
        let usages = main
            .block()
            .operations()
            .iter()
            .filter_map(|operation| plan.computeDeviceUsageForMLProgramOperation(&operation))
            .collect::<Vec<_>>();
        Ok(!usages.is_empty()
            && usages
                .iter()
                .all(|usage| usage.preferredComputeDevice().isKindOfClass(MLNeuralEngineComputeDevice::class())))
    }
}

/// Le dossier d'un modèle, effacé avec lui. Un programme tué n'efface rien, et c'est ainsi que finit presque toujours un
/// programme de visée : le dossier porte le numéro du sien, pour que le suivant s'en charge.
struct Files {
    folder: PathBuf,
}

/// Le début du nom de ces dossiers. Viennent ensuite le numéro du processus, puis celui du modèle.
const FOLDERS: &str = "aimlabs-detector-";

impl Files {
    fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let (shared, number) = (std::env::temp_dir(), COUNT.fetch_add(1, Ordering::Relaxed));
        if number == 0 {
            sweep(&shared);
        }
        Self { folder: shared.join(format!("{FOLDERS}{}-{number}", std::process::id())) }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        // Au pire, le prochain détecteur s'en chargera.
        let _ = fs::remove_dir_all(&self.folder);
    }
}

/// Efface ce qu'ont laissé dans `shared` des programmes qui ne tournent plus.
fn sweep(shared: &Path) {
    for entry in fs::read_dir(shared).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let owner = name.to_str().and_then(|name| name.strip_prefix(FOLDERS)?.split('-').next()?.parse().ok());
        if owner.and_then(Pid::from_raw).is_some_and(|owner| test_kill_process(owner) == Err(Errno::SRCH)) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_killed_program_left_is_swept_away_and_nothing_else() {
        let shared = tempfile::tempdir().unwrap();
        // Il a fini, et on l'a attendu : son numéro n'est plus à personne.
        let mut gone = std::process::Command::new("true").spawn().unwrap();
        gone.wait().unwrap();
        let left = [format!("{FOLDERS}{}-0", gone.id()), format!("{FOLDERS}{}-1", gone.id())];
        let kept = [format!("{FOLDERS}{}-0", std::process::id()), format!("{FOLDERS}notes"), "autre-12-0".into()];
        for name in left.iter().chain(&kept) {
            fs::create_dir_all(shared.path().join(name).join("modele.mlmodelc")).unwrap();
        }
        sweep(shared.path());
        assert!(left.iter().all(|name| !shared.path().join(name).exists()));
        assert!(kept.iter().all(|name| shared.path().join(name).exists()));
    }
}
