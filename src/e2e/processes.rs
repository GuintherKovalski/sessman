//! The orchestration page's Processes tab: what the workspace's sessions are running.
use super::harness::*;

/// Sessions are found in `ps` by their `--resume <id>`.
const ID: &str = "9e1f6b2a-3c4d-4e5f-8a9b-0c1d2e3f4a5b";

fn work() -> Scope {
    let mut s = setup()
        .session(session(ID, "alpha prompt", 300))
        .session(session("s-b", "beta prompt", 200))
        .workspaces(&[("Work", &[ID, "s-b"])])
        .launch();
    s.click_first("WORK");
    s
}

#[test]
fn with_nothing_running_the_tab_says_so() {
    let mut s = work();
    s.click("Orchestration");
    s.click("Processes");
    s.wait_to_see("Nothing is running in this scope's sessions.");
    s.click("Report");
    s.wait_to_see("Fake summary of ");
}

#[test]
fn a_working_session_shows_its_claude_and_bash_command_with_its_time_limit() {
    let mut s = work();
    s.click_first("alpha prompt");
    s.env.hold("hold");
    s.send("SHELL HOLD build it");
    s.wait_to_see("Partial reply");
    s.click("Orchestration");
    s.click("Processes");
    s.wait_to_see("Wait for the build");
    assert!(s.sees("sleep 30"), "the command Bash runs");
    assert!(s.sees("claude -p"), "the session's claude above it");
    assert!(s.sees("left of 1:00"), "how much of its time limit is left");
    assert!(s.sees("Processes · "), "the tab counts them");
    s.click_last("alpha prompt");
    assert!(s.is_selected("alpha prompt"), "the session's name opens it");
    s.env.release("hold");
    s.wait_to_see("Echo: SHELL HOLD build it");
    s.click("Orchestration");
    s.click("Processes");
    s.wait_to_see("Nothing is running in this scope's sessions.");
}

#[test]
fn stop_ends_a_command_and_then_the_sessions_run() {
    // Another test's `sleep 30` may still be running: watch only the one this test starts.
    let sleeps = || -> Vec<String> {
        let out = std::process::Command::new("pgrep").args(["-fx", "sleep 30"]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).split_whitespace().map(str::to_owned).collect()
    };
    let mut s = work();
    let before = sleeps(); // once this test holds the e2e lock, so no other test starts one
    s.click_first("alpha prompt");
    s.env.hold("hold");
    s.send("SHELL HOLD build it");
    s.wait_to_see("Partial reply");
    s.click("Orchestration");
    s.click("Processes");
    s.wait_to_see("Wait for the build");
    let ours: Vec<String> = sleeps().into_iter().filter(|p| !before.contains(p)).collect();
    assert!(!ours.is_empty());
    let sleeping = || sleeps().iter().any(|p| ours.contains(p));
    // The last row is the sleep under the Bash command: it ends, and its shell with it.
    s.click_last("⏹");
    s.wait_until("the sleep ends", |_| !sleeping());
    s.wait_not_to_see("Wait for the build");
    assert!(s.sees("claude -p"), "the session itself keeps working");
    s.click("⏹");
    s.wait_to_see("Nothing is running in this scope's sessions.");
    s.click_first("alpha prompt");
    s.wait_to_see("⏹ Interrupted");
    s.env.release("hold");
}
