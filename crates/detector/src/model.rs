//! Un modèle : ce qu'un réseau a appris, et ce qu'on sait de lui.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use half::f16;
use half::slice::HalfFloatSliceExt;
use safetensors::tensor::{Dtype, SafeTensors, TensorView};
use serde::{Deserialize, Serialize};

use crate::Error;
use crate::evaluation::EvaluationRow;
use crate::plan::{Layer, Plan, Size};
use crate::weights::{Norm, Weights};

/// Un réseau qui a appris, dans la mémoire de la machine : [`Detector::open`](crate::Detector::open) l'exécute.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    card: Card,
    weights: Vec<Weights>,
}

/// Ce qu'on sait d'un modèle. Se lit dans son fichier sans le charger : [`Card::read`]. Son nom est celui du fichier.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    /// L'empreinte du réseau qui l'a appris : voir [`Card::is_readable`].
    pub(crate) network: String,
    pub size: Size,
    /// Côté des images dont il a appris, en pixels. Il en regarde de plus grandes aussi bien.
    pub side: u32,
    /// Combien de lots d'images il a vus.
    pub steps: u32,
    /// En secondes depuis 1970.
    pub created_at: u64,
    /// Sa justesse, par distance.
    pub evaluation: Vec<EvaluationRow>,
}

/// Sous quel nom la carte est rangée dans l'en-tête du fichier.
const CARD: &str = "aimlabs-detector";
/// Un en-tête plus long que cela n'est pas le nôtre.
const LONGEST_HEADER: u64 = 1 << 20;
/// La variable qui dit où le labo range les modèles.
const FOLDER: &str = "AIMLABS_MODELS";

impl Model {
    /// Les modèles livrés avec le programme.
    pub const BUILTIN: [&str; 2] = ["petit", "grand"];
    /// L'extension du fichier d'un modèle.
    pub const EXTENSION: &str = "safetensors";

    /// Tous les noms que comprend [`Model::named`] : les modèles livrés, puis ceux du labo que cette version du programme sait
    /// lire.
    pub fn names() -> Vec<String> {
        let trained = std::env::var_os(FOLDER).map(|folder| Self::trained(Path::new(&folder))).unwrap_or_default();
        Self::BUILTIN.map(str::to_owned).into_iter().chain(trained).collect()
    }

    /// Les noms des modèles de ce dossier que cette version du programme sait lire, à part ceux des modèles livrés, qui
    /// passent devant.
    fn trained(folder: &Path) -> Vec<String> {
        let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
        let models = files.filter(|path| path.extension().is_some_and(|extension| extension == Self::EXTENSION));
        let readable = models.filter(|path| Card::read(path).is_ok_and(|card| card.is_readable()));
        let names = readable.filter_map(|path| Some(path.file_stem()?.to_str()?.to_owned()));
        let mut names: Vec<String> = names.filter(|name| !Self::BUILTIN.contains(&name.as_str())).collect();
        names.sort();
        names
    }

    /// Un modèle livré avec le programme.
    pub fn builtin(name: &str) -> Result<Self, Error> {
        let bytes: &[u8] = match name {
            "petit" => include_bytes!("../models/petit.safetensors"),
            "grand" => include_bytes!("../models/grand.safetensors"),
            _ => return Err(Error::NoSuchModel { name: name.into() }),
        };
        Self::parse(bytes).map_err(|reason| Error::BadModel { path: name.into(), reason })
    }

    /// Le modèle de ce nom : livré avec le programme, ou entraîné dans le labo. Celui-ci dit où il les range aux programmes
    /// de visée qu'il lance, par la variable `AIMLABS_MODELS`.
    pub fn named(name: &str) -> Result<Self, Error> {
        match std::env::var_os(FOLDER) {
            Some(folder) => Self::find(name, folder),
            None => Self::builtin(name),
        }
    }

    /// Le modèle de ce nom : livré avec le programme, ou rangé dans ce dossier.
    pub fn find(name: &str, folder: impl AsRef<Path>) -> Result<Self, Error> {
        let path = folder.as_ref().join(name).with_added_extension(Self::EXTENSION);
        if Self::BUILTIN.contains(&name) || !path.is_file() { Self::builtin(name) } else { Self::open(path) }
    }

    /// Lit un modèle dans un fichier.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, Error> {
        let path = path.as_ref();
        let bytes = std::fs::read(path).map_err(|source| Error::File { path: path.into(), source })?;
        Self::parse(&bytes).map_err(|reason| Error::BadModel { path: path.into(), reason })
    }

    /// Écrit le modèle dans un fichier, d'un coup : un lecteur ne le voit jamais à moitié écrit.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), Error> {
        let path = path.as_ref();
        write_whole(path, &self.to_bytes()).map_err(|source| Error::File { path: path.into(), source })
    }

    #[cfg(feature = "train")]
    pub(crate) fn new(card: Card, weights: Vec<Weights>) -> Self {
        Self { card, weights }
    }

    pub fn card(&self) -> &Card {
        &self.card
    }

    pub(crate) fn weights(&self) -> &[Weights] {
        &self.weights
    }

    fn to_bytes(&self) -> Vec<u8> {
        let mut tensors: Vec<(String, Packed)> = Vec::new();
        for (index, (layer, weights)) in Plan::new(self.card.size).layers.iter().zip(&self.weights).enumerate() {
            let mut add = |name: &str, packed: Packed| tensors.push((format!("{index}.{name}"), packed));
            let kernel = vec![layer.outputs, layer.inputs, layer.kernel, layer.kernel];
            add("kernel", Packed::halves(&weights.kernel, kernel));
            add("bias", Packed::floats(&weights.bias));
            if let Some(norm) = &weights.norm {
                add("scale", Packed::floats(&norm.scale));
                add("mean", Packed::floats(&norm.mean));
                add("variance", Packed::floats(&norm.variance));
            }
        }
        let card = serde_json::to_string(&self.card).expect("une carte s'écrit en JSON");
        let views = tensors.iter().map(|(name, packed)| (name.as_str(), packed));
        safetensors::serialize(views, Some(HashMap::from([(CARD.to_owned(), card)])))
            .expect("les formes viennent du plan")
    }

    fn parse(bytes: &[u8]) -> Result<Self, String> {
        let (_, header) = SafeTensors::read_metadata(bytes).map_err(|error| error.to_string())?;
        let card = Card::find(header.metadata().as_ref())?;
        if !card.is_readable() {
            return Err("il vient d'une autre version du réseau, il faut l'entraîner à nouveau".into());
        }
        let tensors = SafeTensors::deserialize(bytes).map_err(|error| error.to_string())?;
        let plan = Plan::new(card.size);
        let read = |index: usize, name: &str, count: usize| {
            let name = format!("{index}.{name}");
            let values = tensors.tensor(&name).map_err(|error| error.to_string()).and_then(|view| floats(&view))?;
            if values.len() == count { Ok(values) } else { Err(format!("« {name} » n'a pas la taille attendue")) }
        };
        let layer = |(index, layer): (usize, &Layer)| {
            Ok(Weights {
                kernel: read(index, "kernel", layer.kernel_len())?,
                bias: read(index, "bias", layer.outputs)?,
                norm: layer
                    .activated
                    .then(|| {
                        Ok::<_, String>(Norm {
                            scale: read(index, "scale", layer.outputs)?,
                            mean: read(index, "mean", layer.outputs)?,
                            variance: read(index, "variance", layer.outputs)?,
                        })
                    })
                    .transpose()?,
            })
        };
        let weights = plan.layers.iter().enumerate().map(layer).collect::<Result<_, String>>()?;
        Ok(Self { card, weights })
    }
}

impl Card {
    /// Lit la carte d'un modèle dans son fichier, et rien d'autre.
    pub fn read(path: impl AsRef<Path>) -> Result<Self, Error> {
        let path = path.as_ref();
        let header = read_header(path).map_err(|source| match source.kind() {
            io::ErrorKind::UnexpectedEof => Error::BadModel { path: path.into(), reason: "il est trop court".into() },
            _ => Error::File { path: path.into(), source },
        })?;
        Self::parse(&header).map_err(|reason| Error::BadModel { path: path.into(), reason })
    }

    /// Cette version du programme sait se servir de ce modèle. Un autre réseau que le sien n'aurait pas les mêmes nombres, ou
    /// n'en ferait pas la même chose.
    pub fn is_readable(&self) -> bool {
        self.network == Plan::new(self.size).fingerprint()
    }

    /// Millions de nombres que le réseau a appris.
    pub fn parameters(&self) -> f32 {
        Plan::new(self.size).parameters() as f32 / 1e6
    }

    fn parse(header: &[u8]) -> Result<Self, String> {
        #[derive(Deserialize)]
        struct Header {
            #[serde(rename = "__metadata__")]
            metadata: Option<HashMap<String, String>>,
        }
        let header: Header = serde_json::from_slice(header).map_err(|error| error.to_string())?;
        Self::find(header.metadata.as_ref())
    }

    fn find(metadata: Option<&HashMap<String, String>>) -> Result<Self, String> {
        let card = metadata.and_then(|metadata| metadata.get(CARD)).ok_or("il n'a pas de carte")?;
        serde_json::from_str(card).map_err(|error| error.to_string())
    }
}

/// L'en-tête d'un fichier safetensors : sa longueur sur huit octets, puis du JSON.
fn read_header(path: &Path) -> io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    let mut length = [0; 8];
    file.read_exact(&mut length)?;
    let mut header = Vec::new();
    file.take(u64::from_le_bytes(length).min(LONGEST_HEADER)).read_to_end(&mut header)?;
    Ok(header)
}

/// Écrit à côté, puis renomme.
pub(crate) fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut beside = path.as_os_str().to_owned();
    beside.push(".part");
    let beside = PathBuf::from(beside);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(&beside, bytes)?;
    std::fs::rename(&beside, path)
}

/// Des nombres tels qu'ils sont rangés dans le fichier.
pub(crate) struct Packed {
    dtype: Dtype,
    shape: Vec<usize>,
    bytes: Vec<u8>,
}

impl Packed {
    pub fn floats(values: &[f32]) -> Self {
        let bytes = values.iter().flat_map(|value| value.to_le_bytes()).collect();
        Self { dtype: Dtype::F32, shape: vec![values.len()], bytes }
    }

    /// Sur seize bits : les noyaux font tout le poids du fichier, et n'ont pas besoin de plus.
    fn halves(values: &[f32], shape: Vec<usize>) -> Self {
        let bytes = values.iter().flat_map(|value| f16::from_f32(*value).to_le_bytes()).collect();
        Self { dtype: Dtype::F16, shape, bytes }
    }
}

impl safetensors::View for &Packed {
    fn dtype(&self) -> Dtype {
        self.dtype
    }

    fn shape(&self) -> &[usize] {
        &self.shape
    }

    fn data(&self) -> Cow<'_, [u8]> {
        Cow::Borrowed(&self.bytes)
    }

    fn data_len(&self) -> usize {
        self.bytes.len()
    }
}

pub(crate) fn floats(view: &TensorView) -> Result<Vec<f32>, String> {
    match view.dtype() {
        Dtype::F32 => Ok(view.data().as_chunks().0.iter().map(|bytes| f32::from_le_bytes(*bytes)).collect()),
        Dtype::F16 => {
            let halves: Vec<f16> = view.data().as_chunks().0.iter().map(|bytes| f16::from_le_bytes(*bytes)).collect();
            Ok(halves.to_f32_vec())
        }
        other => Err(format!("des nombres d'un type inattendu ({other:?})")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_of_another_network_is_refused_and_not_offered() {
        let folder = tempfile::tempdir().unwrap();
        let file = |name: &str| folder.path().join(name).with_added_extension(Model::EXTENSION);
        let mut model = Model::builtin("petit").unwrap();
        for name in ["tete-v2", "tete-v1", "petit"] {
            model.save(file(name)).unwrap();
        }
        model.card.network = "0123456789abcdef".into();
        model.save(file("hier")).unwrap();
        std::fs::write(file("abime"), "rien d'un modèle").unwrap();
        std::fs::write(folder.path().join("notes.txt"), "").unwrap();

        let Err(Error::BadModel { reason, .. }) = Model::open(file("hier")) else { panic!("il ne va pas ici") };
        assert!(reason.contains("autre version"), "{reason}");
        assert!(!Card::read(file("hier")).unwrap().is_readable());
        assert_eq!(Model::trained(folder.path()), ["tete-v1", "tete-v2"]);
        assert_eq!(Model::trained(&folder.path().join("absent")), Vec::<String>::new());
    }
}
