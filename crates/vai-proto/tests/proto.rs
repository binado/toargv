use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::json;
use vai_proto::{
    Argv, Cancel, Handshake, JobId, JobState, ParseError, Request, Status, Submit, SweepName,
    Target, Threads, Wait,
};

fn argv(words: &[&str]) -> Argv {
    Argv::new(words.iter().map(|word| (*word).to_owned()).collect()).unwrap()
}

fn round_trip(request: &Request) -> serde_json::Value {
    let text = serde_json::to_string(request).unwrap();
    assert!(!text.contains('\n'), "one request per line: {text}");
    let back: Request = serde_json::from_str(&text).unwrap();
    assert_eq!(&back, request);
    serde_json::from_str(&text).unwrap()
}

// Argv

#[test]
fn an_argv_needs_a_program() {
    assert_eq!(Argv::new(Vec::new()), Err(ParseError::EmptyArgv));
    let error = serde_json::from_value::<Argv>(json!([])).unwrap_err();
    assert!(error.to_string().contains("at least a program"), "{error}");
}

#[test]
fn an_argv_splits_program_and_arguments() {
    let argv = argv(&["echo", "a b", "c"]);
    assert_eq!(argv.program(), "echo");
    assert_eq!(argv.args(), ["a b", "c"]);
    assert_eq!(argv.words().len(), 3);
}

// Job ids and states

#[test]
fn job_ids_are_digits_only() {
    assert_eq!("42".parse(), Ok(JobId::new(42)));
    for text in ["", "+1", "-1", "1.0", "x", "18446744073709551616"] {
        assert_eq!(
            text.parse::<JobId>(),
            Err(ParseError::JobId(text.to_owned())),
            "{text:?}"
        );
    }
    assert_eq!(JobId::new(7).next(), JobId::new(8));
    assert_eq!(json!(JobId::new(7)), json!(7));
}

#[test]
fn final_states_and_reservations_follow_the_state_diagram() {
    use JobState::*;
    let all = [
        Queued, Paused, Running, Succeeded, Failed, Cancelled, Orphaned, Lost, Stale,
    ];
    let finals: Vec<_> = all.into_iter().filter(|state| state.is_final()).collect();
    assert_eq!(finals, [Succeeded, Failed, Cancelled, Lost]);
    let holding: Vec<_> = all
        .into_iter()
        .filter(|state| state.holds_reservation())
        .collect();
    assert_eq!(holding, [Running, Orphaned]);
    assert_eq!(json!(Orphaned), json!("orphaned"));
}

// Targets

#[test]
fn targets_parse_ids_sweep_jobs_and_sweeps() {
    assert_eq!("12".parse(), Ok(Target::Job(JobId::new(12))));

    let Ok(Target::SweepJob(job)) = "grid-1.3".parse() else {
        panic!("not a sweep job");
    };
    assert_eq!(job.sweep().as_str(), "grid-1");
    assert_eq!(job.index(), 3);

    let Ok(Target::Sweep(name)) = "grid_a".parse() else {
        panic!("not a sweep");
    };
    assert_eq!(name.as_str(), "grid_a");

    for text in ["12", "grid-1.3", "grid_a"] {
        let target: Target = text.parse().unwrap();
        assert_eq!(target.to_string(), text);
        assert_eq!(json!(target), json!(text));
    }
}

#[test]
fn malformed_targets_are_errors() {
    for text in [
        "", "grid.", ".3", "grid.x", "grid.+3", "a.b.c", "a/b", "../x", "1.2",
    ] {
        assert_eq!(
            text.parse::<Target>(),
            Err(ParseError::Target(text.to_owned())),
            "{text:?}"
        );
    }
    assert!(serde_json::from_value::<Target>(json!("a/b")).is_err());
}

#[test]
fn sweep_names_are_safe_file_names_and_never_ids() {
    for text in ["", "123", "a.b", "a/b", "..", "a b", "é"] {
        assert_eq!(
            text.parse::<SweepName>(),
            Err(ParseError::SweepName(text.to_owned())),
            "{text:?}"
        );
    }
    assert!("1st-run_2".parse::<SweepName>().is_ok());
}

// Threads

#[test]
fn threads_parse_auto_off_and_counts() {
    assert_eq!("auto".parse(), Ok(Threads::Auto));
    assert_eq!("off".parse(), Ok(Threads::Off));
    assert_eq!("8".parse(), Ok(Threads::Count(NonZeroU32::new(8).unwrap())));
    assert_eq!(Threads::default(), Threads::Auto);
    for text in ["", "0", "-1", "+2", "Auto", "two"] {
        assert_eq!(
            text.parse::<Threads>(),
            Err(ParseError::Threads(text.to_owned())),
            "{text:?}"
        );
    }
    for text in ["auto", "off", "8"] {
        assert_eq!(text.parse::<Threads>().unwrap().to_string(), text);
    }
}

// Handshake

#[test]
fn a_matching_protocol_passes_whatever_the_releases() {
    assert_eq!(Handshake::new("0.4.0").check("0.5.0"), Ok(()));
}

#[test]
fn a_protocol_mismatch_says_how_to_fix_it() {
    let handshake: Handshake =
        serde_json::from_value(json!({"daemon_version": "0.4.0", "protocol": 0})).unwrap();
    let error = handshake.check("0.5.0").unwrap_err();
    assert_eq!(
        error.to_string(),
        "daemon is 0.4.0, client is 0.5.0: run `vai daemon restart`"
    );
}

// Requests

#[test]
fn a_submit_carries_everything_the_client_captured() {
    let env = BTreeMap::from([("PATH".to_owned(), "/bin".to_owned())]);
    let request = Request::Submit(
        Submit::new(argv(&["python", "fit.py"]), PathBuf::from("/work"))
            .with_env(env.clone())
            .with_cpus(NonZeroU32::new(4).unwrap())
            .with_threads(Threads::Off)
            .with_label("fit")
            .with_session("s1"),
    );

    let value = round_trip(&request);

    assert_eq!(value["type"], "submit");
    assert_eq!(value["argv"], json!(["python", "fit.py"]));
    assert_eq!(value["cpus"], 4);
    assert_eq!(value["threads"], "off");
    let Request::Submit(submit) = request else {
        unreachable!()
    };
    assert_eq!(submit.env(), &env);
    assert_eq!(submit.label(), Some("fit"));
    assert_eq!(submit.session(), Some("s1"));
}

#[test]
fn a_submit_defaults_to_one_cpu_and_auto_threads() {
    let submit = Submit::new(argv(&["true"]), PathBuf::from("/"));
    assert_eq!(submit.cpus().get(), 1);
    assert_eq!(submit.threads(), Threads::Auto);
    assert!(submit.env().is_empty());
}

#[test]
fn a_submit_with_zero_cpus_or_no_program_is_rejected() {
    let base = json!({
        "type": "submit", "argv": ["true"], "cwd": "/", "env": {},
        "cpus": 1, "threads": "auto", "label": null, "session": null,
    });
    assert!(serde_json::from_value::<Request>(base.clone()).is_ok());

    for (field, value) in [("cpus", json!(0)), ("argv", json!([]))] {
        let mut bad = base.clone();
        bad[field] = value;
        assert!(serde_json::from_value::<Request>(bad).is_err(), "{field}");
    }
}

#[test]
fn status_wait_and_cancel_round_trip() {
    let target: Target = "grid.2".parse().unwrap();

    let value = round_trip(&Request::Status(
        Status::all().of(target.clone()).in_session("s1"),
    ));
    assert_eq!(value["type"], "status");
    assert_eq!(value["target"], "grid.2");

    let wait = Wait::new(vec![target.clone()]).with_timeout(Duration::from_secs(600));
    assert_eq!(wait.timeout(), Some(Duration::from_secs(600)));
    let value = round_trip(&Request::Wait(wait));
    assert_eq!(value["timeout_ms"], 600_000);

    assert_eq!(Wait::new(Vec::new()).timeout(), None);

    let value = round_trip(&Request::Cancel(Cancel::new(vec![target])));
    assert_eq!(value["targets"], json!(["grid.2"]));
}
