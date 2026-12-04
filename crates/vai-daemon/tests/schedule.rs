use std::num::NonZeroU32;

use vai_daemon::{End, State, StateError, schedule};
use vai_proto::{JobId, JobState};

fn cpus(n: u32) -> NonZeroU32 {
    NonZeroU32::new(n).unwrap()
}

fn state(capacity: u32) -> State {
    State::new(cpus(capacity))
}

fn started(state: &mut State) -> Vec<u64> {
    schedule(state)
        .iter()
        .map(|start| start.id().get())
        .collect()
}

fn job_state(state: &State, id: JobId) -> JobState {
    state.job(id).unwrap().state()
}

#[test]
fn ids_count_from_one() {
    let mut state = state(4);
    assert_eq!(state.submit(cpus(1)), Ok(JobId::new(1)));
    assert_eq!(state.submit(cpus(1)), Ok(JobId::new(2)));
}

#[test]
fn a_job_that_fits_starts_and_reserves_its_cpus() {
    let mut state = state(4);
    let id = state.submit(cpus(3)).unwrap();

    let starts = schedule(&mut state);

    assert_eq!(starts.len(), 1);
    assert_eq!((starts[0].id(), starts[0].cpus()), (id, cpus(3)));
    assert_eq!(job_state(&state, id), JobState::Running);
    assert_eq!(state.free_cpus(), 1);
    assert!(schedule(&mut state).is_empty(), "a job starts once");
}

#[test]
fn a_job_that_does_not_fit_waits() {
    let mut state = state(4);
    state.submit(cpus(4)).unwrap();
    let second = state.submit(cpus(4)).unwrap();

    assert_eq!(started(&mut state), [1]);
    assert_eq!(job_state(&state, second), JobState::Queued);
    assert_eq!(state.free_cpus(), 0);
}

#[test]
fn jobs_that_fit_start_in_submit_order() {
    let mut state = state(4);
    for _ in 0..6 {
        state.submit(cpus(1)).unwrap();
    }
    assert_eq!(started(&mut state), [1, 2, 3, 4]);
}

#[test]
fn a_smaller_later_job_backfills_past_a_larger_waiting_one() {
    let mut state = state(4);
    state.submit(cpus(3)).unwrap();
    state.submit(cpus(2)).unwrap();
    state.submit(cpus(1)).unwrap();

    assert_eq!(started(&mut state), [1, 3]);
    assert_eq!(job_state(&state, JobId::new(2)), JobState::Queued);
}

#[test]
fn finishing_a_job_frees_its_cpus_for_the_next_pass() {
    let mut state = state(4);
    let first = state.submit(cpus(4)).unwrap();
    let second = state.submit(cpus(2)).unwrap();
    assert_eq!(started(&mut state), [1]);

    state.finish(first, End::Succeeded).unwrap();

    assert_eq!(job_state(&state, first), JobState::Succeeded);
    assert_eq!(state.free_cpus(), 4);
    assert_eq!(started(&mut state), [second.get()]);
    assert_eq!(state.free_cpus(), 2);
}

#[test]
fn every_end_is_final() {
    for end in [End::Succeeded, End::Failed, End::Cancelled, End::Lost] {
        assert!(JobState::from(end).is_final(), "{end:?}");
    }
}

#[test]
fn a_job_larger_than_the_budget_is_refused() {
    let mut state = state(4);
    assert_eq!(
        state.submit(cpus(5)),
        Err(StateError::TooLarge {
            cpus: cpus(5),
            capacity: cpus(4)
        })
    );
    assert_eq!(
        StateError::TooLarge {
            cpus: cpus(5),
            capacity: cpus(4)
        }
        .to_string(),
        "the job needs 5 CPUs but the budget is 4"
    );
}

#[test]
fn only_a_job_holding_a_reservation_can_finish() {
    let mut state = state(4);
    let queued = state.submit(cpus(1)).unwrap();
    assert_eq!(
        state.finish(queued, End::Failed),
        Err(StateError::NotRunning {
            id: queued,
            state: JobState::Queued
        })
    );

    schedule(&mut state);
    state.finish(queued, End::Failed).unwrap();
    assert!(matches!(
        state.finish(queued, End::Failed),
        Err(StateError::NotRunning { .. })
    ));
    assert_eq!(state.free_cpus(), 4, "a reservation is released once");

    assert_eq!(
        state.finish(JobId::new(99), End::Failed),
        Err(StateError::UnknownJob(JobId::new(99)))
    );
}
