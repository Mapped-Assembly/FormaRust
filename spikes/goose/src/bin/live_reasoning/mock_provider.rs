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
            0 | 2 => {
                if turn == 2 {
                    assert!(last.contains("observe_required"));
                }
                Message::assistant().with_tool_request(
                    format!("read-{turn}"),
                    Ok(CallToolRequestParams::new("observe").with_arguments(Default::default())),
                )
            }
            1 => {
                assert!(last.contains("snapshot") && last.contains("runtime_revision"));
                let args = json!({"seconds":0.02}).as_object().unwrap().clone();
                Message::assistant().with_tool_request(
                    "hold",
                    Ok(CallToolRequestParams::new("wait").with_arguments(args)),
                )
            }
            3 => {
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
    for limit in [4, 1] {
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
            assert!(trace.physical_calls.is_empty());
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
        tokio::time::timeout(Duration::from_secs(20), machine.run(&runtime, "embodied-probe", &emitter))
            .await
            .unwrap()
            .unwrap();
        let state = trace.lock().unwrap();
        assert!(state.last_revision.unwrap() > revision);
        revision = state.last_revision.unwrap();
    }
    let state = trace.lock().unwrap();
    assert_eq!(state.reported_tokens, 96);
    assert_eq!(state.inference_requests, 8);
    assert_eq!(state.timeline.len(), 6);
}
