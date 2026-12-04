//! The Info tab's goal: summarizing it, ticking its checklist, asking about it.
use super::harness::*;
use eframe::egui::Key;
use serde_json::{Value, json};

fn info_of_one() -> Scope {
    let mut s = setup().session(session("s-a", "alpha prompt", 100).reply("alpha reply")).launch();
    s.click("alpha prompt");
    s.click("Info");
    s
}

#[test]
fn summarize_goal_writes_the_goal_and_its_checklist() {
    let mut s = info_of_one();
    s.click("Summarize goal");
    s.wait_to_see("Ship the fake feature");
    assert!(s.sees("1 of 2 done"));
    assert!(s.is_selected("Write the parser"), "ticked where the conversation shows it done");
    assert!(!s.is_selected("Add the tests"));
    assert!(s.sees("Summarize again"));
    let goals = s.env.config_json("goals.json");
    assert_eq!(goals["s-a"], "GOAL: Ship the fake feature\n- [x] Write the parser\n- [ ] Add the tests");
    let call = s.env.calls().into_iter().rfind(|c| c["args"].as_array().unwrap().iter().any(|a| a.as_str().unwrap().contains("overall goal"))).unwrap();
    let request = call["args"].as_array().unwrap().last().unwrap().as_str().unwrap().to_owned();
    assert!(request.contains("USER: alpha prompt\nCLAUDE: alpha reply"), "it reads a digest of the conversation");
}

#[test]
fn ticking_a_subgoal_saves_it() {
    let mut s = setup()
        .session(session("s-a", "alpha prompt", 100))
        .config("goals.json", json!({"s-a": "GOAL: Do it\n- [ ] first\n- [ ] second"}))
        .launch();
    s.click("alpha prompt");
    s.click("Info");
    assert!(s.sees("0 of 2 done"));
    s.click("second");
    assert!(s.sees("1 of 2 done"));
    assert_eq!(s.env.config_json("goals.json")["s-a"], "GOAL: Do it\n- [ ] first\n- [x] second");
}

#[test]
fn a_question_about_the_goal_is_answered_without_touching_the_session() {
    let mut s = info_of_one();
    s.type_in("goal-question-input", "what is left?");
    s.press(Key::Enter);
    s.wait_to_see("Fake side answer");
    assert!(s.sees("what is left?"));
    assert_eq!(s.field_text("goal-question-input"), "");
    let call = s.env.calls().into_iter().rfind(|c| c["args"].as_array().unwrap().iter().any(|a| a == "--fork-session")).unwrap();
    let args: Vec<&str> = call["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap()).collect();
    assert!(args.windows(2).any(|w| w == ["--resume", "s-a"]));
    assert!(args.contains(&"--no-session-persistence"));
    assert!(args.last().unwrap().ends_with("Question: what is left?"));
    assert!(s.env.runs().is_empty());
    s.click("×");
    assert!(!s.sees("Fake side answer"));
}

#[test]
fn a_session_without_a_goal_can_ask_for_one() {
    let mut s = setup().session(session("s-a", "alpha prompt", 100)).launch();
    s.click("alpha prompt");
    s.click("Info");
    assert!(s.sees("No goal summarized yet"));
    assert!(!s.sees("First prompt: alpha prompt…"), "the first prompt isn't shown as a goal");
    assert!(s.sees("Summarize goal"));
}

#[test]
fn the_model_shows_the_default_before_any_reply() {
    let s = setup().session(session("s-a", "alpha prompt", 100)).setting("model", json!("opus"));
    let folder = s.env().folder("newproj");
    let mut s = s.workspaces_json(json!({"list": [{"name": "Work", "sessions": ["s-a"], "folder": folder}]})).launch();
    s.click_first("WORK");
    s.click("+  New session");
    s.click("Info");
    assert!(!s.sees("unknown yet"));
    assert!(s.sees("(scope settings)"), "where the default comes from");
    // The Info tab and the new session page pick the same thing.
    s.click_first("claude-opus-5-5 ⏷");
    s.click("claude-sonnet-5-5");
    assert!(!s.sees("claude-opus-5-5 ⏷"), "both show the pick");
}

#[test]
fn the_model_of_a_session_can_be_switched_between_runs() {
    let mut s = setup().session(session("s-a", "alpha prompt", 100).reply("alpha reply")).setting("model", json!("opus")).launch();
    s.click("alpha prompt");
    s.click("Info");
    s.click("claude-opus-5-5 ⏷");
    s.click("claude-sonnet-5-5");
    assert!(s.sees("(this session; later prompts keep it)"));
    assert_eq!(s.env.config_json("state.json")["choices"]["s-a"]["model"], "claude-sonnet-5-5", "kept across restarts");
    s.send("next");
    s.wait_to_see("Echo: next");
    s.send("again");
    s.wait_to_see("Echo: again");
    let runs: Vec<Vec<Value>> = s.env.calls().into_iter().map(|c| c["args"].as_array().unwrap().clone()).filter(|a| a.iter().any(|x| x == "--resume")).filter(|a| !a.iter().any(|x| x == "--fork-session")).collect();
    assert_eq!(runs.len(), 2);
    for args in runs {
        assert!(args.windows(2).any(|w| w[0] == "--resume" && w[1] == "s-a"), "the same session: {args:?}");
        assert!(args.windows(2).any(|w| w[0] == "--model" && w[1] == "claude-sonnet-5-5"), "{args:?}");
    }
    // Back to the default: the session's pick is dropped.
    s.click("claude-sonnet-5-5 ⏷");
    s.click("claude-opus-5-5 (default)");
    assert!(s.env.config_json("state.json")["choices"].get("s-a").is_none());
}

#[test]
fn a_side_answer_keeps_copy_and_close_in_view_while_scrolled() {
    let mut s = info_of_one();
    let long: String = (1..=80).map(|n| format!("answer line {n}\n\n")).collect();
    std::fs::write(s.env.fake.join("btw"), &long).unwrap();
    s.type_in("goal-question-input", "tell me everything");
    s.press(Key::Enter);
    s.wait_to_see("answer line 80");
    // The answers stick to the bottom, so the question (the card's top) is scrolled out above.
    s.frames(30); // the answers settle at their bottom
    let question = s.top_of("tell me everything");
    let close = s.top_of("×");
    assert!(close > question + 100.0, "× follows the scroll: question at {question}, × at {close}");
    assert!(close < s.top_of("answer line 80"), "above the end of the answer, in view");
    s.click_first("Copy");
    assert_eq!(s.copied.as_deref(), Some(long.trim()), "the side answer's Copy (Info is drawn before the messages)");
    s.click("×");
    assert!(!s.sees("answer line 80"));
}

#[test]
fn a_side_question_can_be_asked_again() {
    let mut s = info_of_one();
    s.type_in("goal-question-input", "what is left?");
    s.press(Key::Enter);
    s.wait_to_see("Fake side answer");
    std::fs::write(s.env.fake.join("btw"), "A fresher answer").unwrap();
    s.click("↻");
    s.wait_to_see("A fresher answer");
    assert!(!s.sees("Fake side answer"), "the new answer takes the old one's place");
    assert!(s.sees("what is left?"));
    let asked = s.env.calls().into_iter().filter(|c| c["args"].as_array().unwrap().iter().any(|a| a == "--fork-session")).count();
    assert_eq!(asked, 2);
}

#[test]
fn copy_puts_the_goal_and_its_checklist_on_the_clipboard() {
    let mut s = setup()
        .session(session("s-a", "alpha prompt", 100))
        .config("goals.json", json!({"s-a": "GOAL: Do it\n- [x] first\n- [ ] second"}))
        .launch();
    s.click("alpha prompt");
    s.click("Info");
    s.click_first("Copy"); // Info is drawn before the messages
    assert_eq!(s.copied.as_deref(), Some("Goal: Do it\n\n- [x] first\n- [ ] second"));
}

#[test]
fn a_drag_from_the_goal_selects_its_checklist_too() {
    let mut s = setup()
        .session(session("s-a", "alpha prompt", 100))
        .config("goals.json", json!({"s-a": "GOAL: Do it\n- [x] first\n- [ ] second"}))
        .launch();
    s.click("alpha prompt");
    s.click("Info");
    s.select_text("Do it", "second");
    s.copy();
    let copied = s.copied.clone().unwrap_or_default();
    assert!(copied.starts_with("Do it") && copied.contains("first") && copied.ends_with("second"), "{copied:?}");
    assert_eq!(s.env.config_json("goals.json")["s-a"], "GOAL: Do it\n- [x] first\n- [ ] second", "selecting ticks nothing");
}
