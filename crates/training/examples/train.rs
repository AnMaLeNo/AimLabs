//! Entraîne un modèle, comme le fera `aimlabs detector train`.
//!
//! ```sh
//! cargo run --release -p aimlabs-training --example train -- --name essai --models modeles [--steps 25000] [--size grand] [--from petit]
//! ```

use std::error::Error;
use std::ops::ControlFlow;

use aimlabs_detector::Size;
use aimlabs_training::{Options, train};

const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/ka");

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| arguments.iter().position(|a| a == name).and_then(|at| arguments.get(at + 1));
    let name = value("--name").ok_or("Il manque --name.")?;
    let models = value("--models").ok_or("Il manque --models.")?;
    let mut options = Options::new(name, models, ASSETS);
    if let Some(steps) = value("--steps") {
        options.steps = steps.parse()?;
    }
    if value("--size").is_some_and(|size| size == "grand") {
        options.size = Size::Large;
    }
    options.from = value("--from").cloned();
    train(&options, |progress| {
        println!("{}", serde_json::to_string(&progress).expect("un progrès s'écrit en JSON"));
        ControlFlow::Continue(())
    })?;
    Ok(())
}
