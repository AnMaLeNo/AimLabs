//! Les types TypeScript du front viennent d'ici. Ce test échoue quand `web/src/api/types.ts` n'est plus à jour ;
//! `UPDATE_TYPES=1 cargo test -p aimlabs-lab --test types` le réécrit.

use std::path::Path;

use aimlabs_core::behavior::{BehaviorReport, Reference, SessionSummary};
use aimlabs_core::bench::BenchPlan;
use aimlabs_core::control::GameCommand;
use aimlabs_core::run::Run;
use aimlabs_lab::api::{
    DetectorOverview, LabInfo, LiveMessage, NewBot, ReferenceChoice, Refusal, TrainingRequest, VisionMeta,
};
use ts_rs::{Config, TS};

#[test]
fn the_front_has_the_current_types() {
    let scratch = tempfile::tempdir().unwrap();
    let config = Config::new().with_out_dir(scratch.path());
    macro_rules! export {
        ($($root:ty),* $(,)?) => { $(<$root>::export_all(&config).unwrap();)* };
    }
    export![
        LabInfo,
        LiveMessage,
        VisionMeta,
        GameCommand,
        NewBot,
        BenchPlan,
        Run,
        SessionSummary,
        BehaviorReport,
        Reference,
        ReferenceChoice,
        DetectorOverview,
        TrainingRequest,
        Refusal,
    ];
    let current = std::fs::read_to_string(scratch.path().join("types.ts")).unwrap();

    let front = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/src/api/types.ts");
    if std::env::var_os("UPDATE_TYPES").is_some() {
        std::fs::write(&front, current).unwrap();
        return;
    }
    let committed = std::fs::read_to_string(&front).unwrap_or_default();
    assert!(committed == current, "web/src/api/types.ts n'est plus à jour : relance ce test avec UPDATE_TYPES=1");
}
