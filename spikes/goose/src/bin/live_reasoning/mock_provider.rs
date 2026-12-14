// Contract test only. No network client, credentials, prerecorded tool results or scoring hints.
use super::*;
use oi_kit_provider_types::{
    base::{stream_from_single_message, MessageStream},
    conversation::token_usage::Usage,
    errors::ProviderError,
};
use rmcp::model::{CallToolRequestParams, Tool};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Offline(AtomicUsize);

#[async_trait]
impl Provider for Offline {
    fn get_name(&self) -> &str {
        "offline"
    }

    async fn stream(
        &self,
        _: &ModelConfig,
        _: &str,
        messages: &[Message],
        tools: &[Tool],
    ) -> Result<MessageStream, ProviderError> {
        let turn = self.0.fetch_add(1, Ordering::SeqCst);
        let has_tool = |name: &str| tools.iter().any(|t| t.name == name);
        assert!(has_tool("observe") && has_tool("wait") && !has_tool("capture_image"));
        let last = serde_json::to_string(messages.last().unwrap()).unwrap();
        let message = match turn {
            0 => {
                assert!(last.contains("host_observation"));
                assert!(last.contains("snapshot") && last.contains("runtime_revision"));
                let args = json!({"seconds":0.02}).as_object().unwrap().clone();
                Message::assistant().with_tool_request(
                    "hold",
                    Ok(CallToolRequestParams::new("wait").with_arguments(args)),
                )
            }
            1 => {
                assert!(last.contains("host_observation"));
                assert!(last.contains("delta") && last.contains("base_revision"));
                Message::assistant().with_text("Observation received.")
            }
            _ => panic!("unexpected inference turn"),
        };
        Ok(stream_from_single_message(
            message,
            ProviderUsage::new("offline".into(), Usage::new(Some(10), Some(2), Some(12))),
        ))
    }
}

#[tokio::test]
#[ignore = "requires the native gantry fixture, run by the Goose workflow"]
async fn offline_provider_contract() {
    let binary = std::env::var("FORMA_TEST_BINARY").unwrap();
    let fixture = std::env::var("FORMA_TRAJECTORY_FIXTURE").unwrap();
    for limit in [2, 1] {
        let mut s = session();
        s.limits.requests = limit;
        s.conversation.push(
            Message::user()
                .with_text("Read and verify a brief hold.")
                .with_generated_id(),
        );
        s.physical = Some(Arc::new(Mutex::new(
            Physical::start(
                &binary,
                &format!("{fixture}/machine-package.json"),
                &format!("{fixture}/observation.json"),
            )
            .unwrap(),
        )));
        let trace = s.trace.clone();
        let provider = Arc::new(Offline(AtomicUsize::new(0)));
        let cancel = CancellationToken::new();
        let machine = generic_machine(provider.clone(), "offline", s.limits, false, cancel.clone());
        let runtime = Runtime {
            session: Mutex::new(s),
            usage: Mutex::new(vec![]),
            effects: Mutex::new(0),
        };
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let emitter = Emitter::new(tx, cancel);
        let result = tokio::time::timeout(
            Duration::from_secs(20),
            machine.run(&runtime, "embodied-probe", &emitter),
        )
        .await
        .unwrap();
        let trace = trace.lock().unwrap();
        assert_eq!(provider.0.load(Ordering::SeqCst), limit);
        assert_eq!(trace.inference_requests, limit);
        assert_eq!(runtime.usage.lock().unwrap().len(), limit);
        assert_eq!(trace.reported_tokens, 12 * limit as u64);
        if limit == 1 {
            assert!(result.is_err() && trace.terminal);
            assert_eq!(trace.physical_calls.len(), 1);
        } else {
            result.unwrap();
            assert!(trace.observed_after_motion && !trace.terminal);
            assert_eq!(
                trace
                    .timeline
                    .iter()
                    .map(|e| e["tool"].as_str().unwrap())
                    .collect::<Vec<_>>(),
                ["observe", "wait", "observe"]
            );
            assert!(trace.last_revision.unwrap() > 0);
        }
    }
}

#[tokio::test]
#[ignore = "requires the native gantry fixture, run by the Goose workflow"]
async fn offline_provider_contract_handoff() {
    let fixture = std::env::var("FORMA_TRAJECTORY_FIXTURE").unwrap();
    let mut s = session();
    s.physical = Some(Arc::new(Mutex::new(
        Physical::start(
            &std::env::var("FORMA_TEST_BINARY").unwrap(),
            &format!("{fixture}/machine-package.json"),
            &format!("{fixture}/observation.json"),
        )
        .unwrap(),
    )));
    let limits = s.limits;
    let trace = s.trace.clone();
    let runtime = Runtime {
        session: Mutex::new(s),
        usage: Mutex::new(vec![]),
        effects: Mutex::new(0),
    };
    let cancel = CancellationToken::new();
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let emitter = Emitter::new(tx, cancel.clone());
    let mut revision = 0;
    for role in ["sender", "receiver"] {
        let boundary = begin_handoff(&runtime, role.into());
        if role == "receiver" {
            assert_eq!(boundary["timeline_index"], 3);
            assert!(boundary["conversation"].to_string().contains("sender"));
            let session = runtime.session.lock().unwrap();
            let prompt = serde_json::to_string(&session.conversation).unwrap();
            assert!(prompt.contains("receiver") && !prompt.contains("sender"));
            assert!(trace.lock().unwrap().last_revision.is_none());
        }
        let machine = generic_machine(
            Arc::new(Offline(AtomicUsize::new(0))),
            "offline",
            limits,
            false,
            cancel.clone(),
        );
        tokio::time::timeout(
            Duration::from_secs(20),
            machine.run(&runtime, "embodied-probe", &emitter),
        )
        .await
        .unwrap()
        .unwrap();
        let state = trace.lock().unwrap();
        assert!(state.last_revision.unwrap() > revision);
        revision = state.last_revision.unwrap();
    }
    let state = trace.lock().unwrap();
    assert_eq!(state.reported_tokens, 48);
    assert_eq!(state.inference_requests, 4);
    assert_eq!(state.timeline.len(), 6);
}

/// Propose a wait, then arrange for a pause to supersede it before dispatch.
struct Interruptible {
    folder: std::path::PathBuf,
    turn: AtomicUsize,
    resumed: Offline,
}

#[async_trait]
impl Provider for Interruptible {
    fn get_name(&self) -> &str {
        "offline"
    }
    async fn stream(
        &self,
        config: &ModelConfig,
        system: &str,
        messages: &[Message],
        tools: &[Tool],
    ) -> Result<MessageStream, ProviderError> {
        let turn = self.turn.fetch_add(1, Ordering::SeqCst);
        let message = match turn {
            0 => Message::assistant().with_tool_request(
                "initial",
                Ok(CallToolRequestParams::new("observe").with_arguments(Default::default())),
            ),
            1 => {
                if std::env::var_os("FORMA_AGENT_CONTROL").is_none() {
                    for (index, (action, text)) in [
                        ("pause", ""),
                        ("ask", "What is measured?"),
                        ("revise", "New objective"),
                        ("resume", ""),
                    ]
                    .iter()
                    .enumerate()
                    {
                        let sequence = index + 1;
                        std::fs::write(
                            self.folder.join(format!("control-{sequence}.json")),
                            json!({"sequence":sequence,"action":action,"text":text}).to_string(),
                        )
                        .unwrap();
                    }
                } else {
                    while !self.folder.join("control-1.json").exists() {
                        tokio::time::sleep(Duration::from_millis(30)).await;
                    }
                }
                Message::assistant().with_tool_request(
                    "superseded",
                    Ok(CallToolRequestParams::new("wait")
                        .with_arguments(json!({"seconds":1.0}).as_object().unwrap().clone())),
                )
            }
            2 => {
                assert!(tools.is_empty());
                let input: Value =
                    serde_json::from_str(&messages.last().unwrap().as_concat_text()).unwrap();
                assert_eq!(input["measurement"]["source"], "simulated_feedback");
                Message::assistant().with_text("I received a measured observation.")
            }
            _ => {
                if turn == 3 {
                    assert!(messages[0].as_concat_text().starts_with("New objective\n"));
                    assert!(!serde_json::to_string(messages)
                        .unwrap()
                        .contains("superseded"));
                }
                return self.resumed.stream(config, system, messages, tools).await;
            }
        };
        Ok(stream_from_single_message(
            message,
            ProviderUsage::new("offline".into(), Usage::new(Some(10), Some(2), Some(12))),
        ))
    }
}

#[tokio::test]
#[ignore = "requires native fixture, exercised by the Goose workflow"]
async fn offline_provider_contract_controls() {
    let fixture = std::env::var("FORMA_TRAJECTORY_FIXTURE").unwrap();
    let mut s = session();
    s.conversation.push(
        Message::user()
            .with_text("Initial objective")
            .with_generated_id(),
    );
    s.physical = Some(Arc::new(Mutex::new(
        Physical::start(
            &std::env::var("FORMA_TEST_BINARY").unwrap(),
            &format!("{fixture}/machine-package.json"),
            &format!("{fixture}/observation.json"),
        )
        .unwrap(),
    )));
    let folder = std::env::var_os("FORMA_AGENT_CONTROL")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("controls-{}", std::process::id())));
    let local = std::env::var_os("FORMA_AGENT_CONTROL").is_none();
    if local {
        std::fs::create_dir(&folder).unwrap();
    }
    let provider = Arc::new(Interruptible {
        folder: folder.clone(),
        turn: AtomicUsize::new(0),
        resumed: Offline(AtomicUsize::new(0)),
    });
    let cancel = CancellationToken::new();
    let machine = generic_machine(provider.clone(), "offline", s.limits, false, cancel.clone());
    let trace = s.trace.clone();
    let runtime = Runtime {
        session: Mutex::new(s),
        usage: Mutex::new(vec![]),
        effects: Mutex::new(0),
    };
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let emitter = Emitter::new(tx, cancel);
    let result = tokio::time::timeout(
        Duration::from_secs(60),
        control::run(
            &machine,
            &runtime,
            &emitter,
            provider.as_ref(),
            "offline",
            "Initial objective",
            &folder,
        ),
    )
    .await
    .unwrap();
    if local {
        std::fs::remove_dir_all(folder).unwrap();
    }
    result.unwrap();
    let t = trace.lock().unwrap();
    assert_eq!(
        t.timeline
            .iter()
            .map(|v| v["tool"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "observe",
            "observe",
            "objective_boundary",
            "observe",
            "wait",
            "observe"
        ]
    );
    assert_eq!(t.mutation_attempts, 1);
    assert_eq!(t.inference_requests, 5);
    assert_eq!(t.reported_tokens, 60);
    assert_eq!(t.physical_calls.len(), 1);
}

/// Synthetic tool contract only. No task solution or model is used here.
struct ProgramProvider {
    turn: AtomicUsize,
    source: String,
    hash: String,
}

#[async_trait]
impl Provider for ProgramProvider {
    fn get_name(&self) -> &str {
        "offline-program"
    }

    async fn stream(
        &self,
        _: &ModelConfig,
        system_prompt: &str,
        messages: &[Message],
        tools: &[Tool],
    ) -> Result<MessageStream, ProviderError> {
        let turn = self.turn.fetch_add(1, Ordering::SeqCst);
        assert!(tools.iter().any(|t| t.name == "program"));
        assert!(system_prompt.contains(programs::PROMPT));
        if turn == 0 {
            if let Some(path) = std::env::var_os("FORMA_PROGRAM_CONTRACT") {
                std::fs::write(path, serde_json::to_vec_pretty(&json!({
                    "source":"actual offline Goose provider callback",
                    "provider_calls":0,"system_prompt":system_prompt,"tools":tools
                })).unwrap()).unwrap();
            }
        }
        let history = serde_json::to_string(messages).unwrap();
        let message = if turn == 6 {
            assert!(history.contains("program_saved"));
            Message::assistant().with_text("Trial recorded.")
        } else {
            let request = match turn {
                0 => json!({"action":"trial","source":json!({
                    "version":1,"name":"failed synthetic probe","inputs":{},"output":"number",
                    "body":[{"op":"require","test":false,"reason":"synthetic precondition"}],
                    "result":0}).to_string()}),
                1 => {
                    assert!(history.contains("synthetic precondition"));
                    json!({"action":"trial","source":self.source})
                }
                2 => {
                    assert!(history.contains(&self.hash));
                    json!({"action":"save","hash":self.hash})
                }
                3 => json!({"action":"list"}),
                4 => json!({"action":"inspect","hash":self.hash}),
                5 => json!({"action":"run","hash":self.hash}),
                _ => panic!("unexpected model turn"),
            };
            Message::assistant().with_tool_request(
                format!("program-{turn}"),
                Ok(CallToolRequestParams::new("program")
                    .with_arguments(request.as_object().unwrap().clone())),
            )
        };
        Ok(stream_from_single_message(
            message,
            ProviderUsage::new("offline".into(), Usage::new(Some(1), Some(1), Some(2))),
        ))
    }
}

#[tokio::test]
#[ignore = "requires isolated FORMA_SKILL_DIR and native service"]
async fn offline_program_authoring() {
    use sha2::{Digest, Sha256};
    let dir = programs::directory().unwrap();
    assert!(!dir.exists() || std::fs::read_dir(&dir).unwrap().next().is_none());
    let fixture = std::env::var("FORMA_TRAJECTORY_FIXTURE").unwrap();
    let mut s = session();
    s.physical = Some(Arc::new(Mutex::new(
        Physical::start(
            &std::env::var("FORMA_TEST_BINARY").unwrap(),
            &format!("{fixture}/machine-package.json"),
            &format!("{fixture}/observation.json"),
        )
        .unwrap(),
    )));
    s.conversation.push(
        Message::user()
            .with_text("Test local control.")
            .with_generated_id(),
    );
    let source=json!({"version":1,"name":"probe","inputs":{},"output":"number",
        "body":[{"op":"repeat","count":2,"body":[{"op":"tool","name":"wait","args":{"seconds":0.02}}]}],
        "result":"$/state/observation/time_s"}).to_string();
    let hash = format!("{:x}", Sha256::digest(source.as_bytes()));
    let provider = Arc::new(ProgramProvider {
        turn: AtomicUsize::new(0),
        source: source.clone(),
        hash: hash.clone(),
    });
    let cancel = CancellationToken::new();
    let machine = generic_machine(provider.clone(), "offline", s.limits, false, cancel.clone());
    let trace = s.trace.clone();
    let runtime = Runtime {
        session: Mutex::new(s),
        usage: Mutex::new(vec![]),
        effects: Mutex::new(0),
    };
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let emitter = Emitter::new(tx, cancel);
    machine
        .run(&runtime, "embodied-probe", &emitter)
        .await
        .unwrap();
    let t = trace.lock().unwrap();
    assert_eq!(t.inference_requests, 7);
    assert_eq!(t.physical_calls.len(), 4);
    assert!(t.observed_after_motion && !t.terminal);
    assert!(t.timeline.iter().any(|event| event["tool"] == "program_trial" && event["completed"] == false));
    assert!(t.timeline.iter().any(|event| event["tool"] == "program_run" && event["completed"] == true));
    assert_eq!(
        std::fs::read_to_string(dir.join(format!("{hash}.json"))).unwrap(),
        source
    );
    if let Some(path) = std::env::var_os("FORMA_PROGRAM_CONTRACT") {
        let output = std::path::PathBuf::from(path).with_extension("summary.json");
        std::fs::write(output, serde_json::to_vec_pretty(&json!({
            "provider_calls":0,"scripted_provider_callbacks":t.inference_requests,
            "physical_calls":t.physical_calls.len(),"source_hash":hash,
            "steps":["failed trial","revised trial","save","list","inspect","run"],
            "autonomous_authorship":false
        })).unwrap()).unwrap();
    }
}
