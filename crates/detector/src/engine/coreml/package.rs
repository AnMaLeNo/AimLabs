//! Écrit le réseau comme un modèle Core ML : un « ML Program », décrit par `MIL.proto`, `Model.proto` et
//! `FeatureTypes.proto` de coremltools, dans un dossier `.mlpackage`.
//!
//! Tout y est en f16, le seul type que calcule le Neural Engine.

use std::path::Path;
use std::{fs, io};

use half::f16;

use super::message::Message;
use crate::plan::{Layer, Machine, Plan};
use crate::weights::Weights;

/// Le nom de l'entrée du modèle.
pub(super) const INPUT: &str = "image";

/// Le jeu d'opérations de macOS 14.
const OPERATIONS: &str = "CoreML7";
const SPECIFICATION: u64 = 8;

/// Les poids, et la description de l'un d'eux, commencent à un multiple de cela, en octets.
const ALIGNMENT: usize = 64;

/// Un type de `MIL.proto`.
#[derive(Clone, Copy)]
#[repr(u64)]
enum Kind {
    Text = 2,
    Half = 10,
    Integer = 23,
}

/// Une valeur du programme : son nom et sa forme.
pub(super) struct Value {
    name: String,
    shape: [usize; 4],
}

/// Le programme en cours d'écriture, opération par opération.
struct Program<'a> {
    learned: &'a [Weights],
    operations: Vec<Message>,
    /// `weight.bin` : un en-tête, puis pour chaque tableau sa description et ses nombres.
    weights: Vec<u8>,
    tables: u32,
}

/// Écrit dans le dossier `path` le réseau, pour une image de `side` pixels de côté. Rend le nom de sa sortie.
pub(super) fn write(path: &Path, plan: &Plan, learned: &[Weights], side: usize) -> io::Result<String> {
    let mut program = Program { learned, operations: Vec::new(), weights: vec![0; ALIGNMENT], tables: 0 };
    let output = plan.run(&mut program, Value { name: INPUT.into(), shape: [1, 3, side, side] });

    let block = Message::default().text(2, &output.name);
    let block = program.operations.into_iter().fold(block, |block, operation| block.message(3, operation));
    let function = Message::default()
        .message(1, named(INPUT, Kind::Half, &[1, 3, side, side]))
        .text(2, OPERATIONS)
        .entry(3, OPERATIONS, block);
    let image = Message::default().integer(1, side as u64).integer(2, side as u64).integer(3, 20);
    let table = Message::default().integers(1, output.shape.map(|size| size as u64)).integer(2, 0x10010);
    let description = Message::default()
        .message(1, Message::default().text(1, INPUT).message(3, Message::default().message(4, image)))
        .message(10, Message::default().text(1, &output.name).message(3, Message::default().message(5, table)));
    let model = Message::default()
        .integer(1, SPECIFICATION)
        .message(2, description)
        .message(502, Message::default().integer(1, 1).entry(2, "main", function));

    let mut weights = program.weights;
    weights[..4].copy_from_slice(&program.tables.to_le_bytes());
    weights[4..8].copy_from_slice(&2_u32.to_le_bytes());

    let root = path.join("Data/com.apple.CoreML");
    fs::create_dir_all(root.join("weights"))?;
    fs::write(root.join("model.mlmodel"), model.encoded())?;
    fs::write(root.join("weights/weight.bin"), weights)?;
    fs::write(path.join("Manifest.json"), MANIFEST)?;
    Ok(output.name)
}

impl Machine for Program<'_> {
    type Value = Value;

    fn convolve(&mut self, index: usize, layer: &Layer, from: &Value) -> Value {
        let name = format!("layer{index}");
        let weights = &self.learned[index];
        // Core ML donne à l'image des valeurs de 0 à 255 ; le réseau les attend de 0 à 1.
        let scale = if from.name == INPUT { 1.0 / 255.0 } else { 1.0 };
        let kernel: Vec<f32> = weights.kernel.iter().map(|weight| weight * scale).collect();
        let (stride, border) = (layer.stride as u64, layer.kernel as u64 / 2);
        let constants = [
            ("weight", self.table(&name, "weight", &kernel, &layer.kernel_shape())),
            ("bias", self.table(&name, "bias", &weights.bias, &[layer.outputs])),
            ("strides", self.constant(&name, "strides", Kind::Integer, &[2], integers([stride; 2]))),
            ("pad_type", self.constant(&name, "pad_type", Kind::Text, &[], text("custom"))),
            ("pad", self.constant(&name, "pad", Kind::Integer, &[4], integers([border; 4]))),
            ("dilations", self.constant(&name, "dilations", Kind::Integer, &[2], integers([1; 2]))),
            ("groups", self.constant(&name, "groups", Kind::Integer, &[], integers([1]))),
        ];
        let [_, _, height, width] = from.shape;
        let shape = [1, layer.outputs, height / layer.stride, width / layer.stride];
        let arguments = constants.iter().map(|(key, constant)| (*key, constant.as_str()));
        let sum = self.operation("conv", format!("{name}_sum"), arguments.chain([("x", from.name.as_str())]), shape);
        if layer.activated { self.operation("relu", name, [("x", sum.name.as_str())], shape) } else { sum }
    }

    fn merge(&mut self, deep: &Value, detail: &Value) -> Value {
        let name = format!("{}_merged", deep.name);
        let twice = self.constant(&name, "twice", Kind::Integer, &[], integers([2]));
        let arguments = [("x", deep.name.as_str()), ("scale_factor_height", &twice), ("scale_factor_width", &twice)];
        let enlarged = self.operation("upsample_nearest_neighbor", format!("{name}_enlarged"), arguments, detail.shape);
        self.operation("add", name, [("x", enlarged.name.as_str()), ("y", detail.name.as_str())], detail.shape)
    }
}

impl Program<'_> {
    fn operation<'a>(
        &mut self,
        kind: &str,
        name: String,
        arguments: impl IntoIterator<Item = (&'a str, &'a str)>,
        shape: [usize; 4],
    ) -> Value {
        let mut operation = Message::default().text(1, kind);
        for (key, value) in arguments {
            let bound = Message::default().message(1, Message::default().text(1, value));
            operation = operation.entry(2, key, bound);
        }
        let label = immediate(Kind::Text, &[], text(&name));
        self.operations.push(operation.message(3, named(&name, Kind::Half, &shape)).entry(5, "name", label));
        Value { name, shape }
    }

    /// Une constante écrite dans le programme lui-même ; rend son nom.
    fn constant(&mut self, owner: &str, role: &str, kind: Kind, shape: &[usize], content: Message) -> String {
        self.declare(format!("{owner}_{role}"), kind, shape, immediate(kind, shape, content))
    }

    /// Des nombres rangés dans `weight.bin` ; rend leur nom.
    fn table(&mut self, owner: &str, role: &str, values: &[f32], shape: &[usize]) -> String {
        // Le programme désigne un tableau par la position de sa description, pas de ses nombres.
        let position = self.weights.len();
        let mut description = Vec::with_capacity(ALIGNMENT);
        description.extend(0xDEAD_BEEF_u32.to_le_bytes());
        description.extend(1_u32.to_le_bytes()); // f16
        description.extend((2 * values.len() as u64).to_le_bytes());
        description.extend(((position + ALIGNMENT) as u64).to_le_bytes());
        description.resize(ALIGNMENT, 0);
        self.weights.extend(description);
        self.weights.extend(values.iter().flat_map(|value| f16::from_f32(*value).to_le_bytes()));
        self.weights.resize(self.weights.len().next_multiple_of(ALIGNMENT), 0);
        self.tables += 1;

        let place = Message::default().text(1, "@model_path/weights/weight.bin").integer(2, position as u64);
        let value = Message::default().message(2, table_type(Kind::Half, shape)).message(5, place);
        self.declare(format!("{owner}_{role}"), Kind::Half, shape, value)
    }

    fn declare(&mut self, name: String, kind: Kind, shape: &[usize], value: Message) -> String {
        let declared = Message::default().text(1, "const").message(3, named(&name, kind, shape));
        let label = immediate(Kind::Text, &[], text(&name));
        self.operations.push(declared.entry(5, "name", label).entry(5, "val", value));
        name
    }
}

fn table_type(kind: Kind, shape: &[usize]) -> Message {
    let typed = Message::default().integer(1, kind as u64).integer(2, shape.len() as u64);
    let sized = |typed: Message, size: &usize| {
        typed.message(3, Message::default().message(1, Message::default().integer(1, *size as u64)))
    };
    Message::default().message(1, shape.iter().fold(typed, sized))
}

fn named(name: &str, kind: Kind, shape: &[usize]) -> Message {
    Message::default().text(1, name).message(2, table_type(kind, shape))
}

/// Une valeur écrite sur place.
fn immediate(kind: Kind, shape: &[usize], content: Message) -> Message {
    Message::default().message(2, table_type(kind, shape)).message(3, Message::default().message(1, content))
}

fn text(value: &str) -> Message {
    Message::default().message(4, Message::default().text(1, value))
}

fn integers<const N: usize>(values: [u64; N]) -> Message {
    Message::default().message(2, Message::default().integers(1, values))
}

const MANIFEST: &str = r#"{
    "fileFormatVersion": "1.0.0",
    "itemInfoEntries": {
        "7A1D3C52-0D5E-4B0E-9C39-3F6D1B6E0001": {
            "author": "com.apple.CoreML",
            "description": "CoreML Model Specification",
            "name": "model.mlmodel",
            "path": "com.apple.CoreML/model.mlmodel"
        },
        "7A1D3C52-0D5E-4B0E-9C39-3F6D1B6E0002": {
            "author": "com.apple.CoreML",
            "description": "CoreML Model Weights",
            "name": "weights",
            "path": "com.apple.CoreML/weights"
        }
    },
    "rootModelIdentifier": "7A1D3C52-0D5E-4B0E-9C39-3F6D1B6E0001"
}
"#;
