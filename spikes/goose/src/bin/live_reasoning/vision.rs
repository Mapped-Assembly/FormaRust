//! A requested image is attached once, after normal inference gates.
use super::*;

const LIMIT: usize = 4;
const MAX_BYTES: u64 = 512 * 1024;

#[derive(Default, Serialize)]
pub(super) struct Vision {
    attempts: usize,
    png_bytes: u64,
    frames_prepared: usize,
    #[serde(skip)]
    pending: Option<(u64, Message)>,
    #[serde(skip)]
    dispatched_id: Option<String>,
}

impl Vision {
    pub(super) fn waiting(&self) -> bool {
        self.pending.is_some()
    }

    /// The provider runner echoes additional messages as conversation effects.
    /// Keep the full pixels in the audit trail, never in subsequent prompts.
    pub(super) fn is_echo(&self, message: &Message) -> bool {
        self.dispatched_id.is_some() && message.id == self.dispatched_id
    }

    pub(super) fn prepare(&mut self, revision: Option<u64>) -> Result<Vec<Message>> {
        let Some((captured, message)) = self.pending.take() else {
            return Ok(vec![]);
        };
        if revision != Some(captured) {
            bail!("Image no longer matches the observed revision");
        }
        self.frames_prepared += 1;
        self.dispatched_id = message.id.clone();
        Ok(vec![message])
    }
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum View {
    #[default]
    Top,
    Oblique,
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CameraInput {
    view: View,
}

pub(super) struct Capture;
impl ToolBase for Capture {
    type Parameter = CameraInput;
    type Output = ToolResult;
    type Error = ErrorData;
    fn name() -> Cow<'static, str> {
        "capture_image".into()
    }
    fn description() -> Option<Cow<'static, str>> {
        Some("After observe, optionally request one scoped orthographic image when measurements are insufficient. Call alone and wait for the image before moving. Four per session. Hidden or omitted geometry may exist. Never infer clearance or contact from pixels.".into())
    }
}

impl AsyncTool<Session> for Capture {
    async fn invoke(session: &Session, input: CameraInput) -> Result<ToolResult, ErrorData> {
        let mut trace = session.trace.lock().unwrap();
        trace.consume(session, false)?;
        let reject = |reason: &'static str| ErrorData::internal_error(reason, None);
        let revision = trace
            .last_revision
            .ok_or_else(|| reject("Observe before capturing"))?;
        let identity = &trace
            .last_observation
            .as_ref()
            .ok_or_else(|| reject("No observation"))?["observation"]["identity"];
        if identity["runtime_revision"] != revision || !identity["epoch"].is_string() {
            return Err(reject("Invalid observation identity"));
        }
        let view = match input.view {
            View::Top => "top",
            View::Oblique => "oblique",
        };
        let command = json!({"op":"capture_image","epoch":identity["epoch"],"expected_revision":revision,"view":view});
        let vision = trace
            .vision
            .as_mut()
            .ok_or_else(|| reject("Vision disabled"))?;
        if vision.waiting() || vision.attempts >= LIMIT {
            return Err(reject("Image pending or capture budget exhausted"));
        }
        vision.attempts += 1;
        let mut runtime = session
            .physical
            .as_ref()
            .ok_or_else(|| reject("Missing service"))?
            .lock()
            .unwrap();
        let start = std::time::Instant::now();
        let result = runtime.call(command.clone());
        let elapsed = start.elapsed().as_micros() as u64;
        trace.timeline.push(
            json!({"tool":"capture_image","command":command,"result":result.as_ref().ok(),
            "error":result.as_ref().err().map(ToString::to_string),"capture_us":elapsed}),
        );
        if runtime.failed {
            trace.terminal = true;
        }
        let mut info = result.map_err(tool_error)?;
        let bytes = info["bytes"].as_u64().unwrap_or(0);
        if info["runtime_revision"] != revision
            || info["epoch"] != command["epoch"]
            || info["view"] != view
            || info["mime_type"] != "image/png"
            || !(1..=MAX_BYTES).contains(&bytes)
        {
            return Err(reject("Invalid or oversized camera response"));
        }
        let data = info
            .as_object_mut()
            .and_then(|o| o.remove("png_base64"))
            .and_then(|v| v.as_str().map(str::to_owned))
            .filter(|s| s.starts_with("iVBORw0KGgo") && s.len() as u64 == 4 * bytes.div_ceil(3))
            .ok_or_else(|| reject("Invalid PNG response"))?;
        let vision = trace.vision.as_mut().unwrap();
        vision.png_bytes += bytes;
        info["capture_us"] = json!(elapsed);
        info["remaining_captures"] = json!(LIMIT - vision.attempts);
        let message=Message::user().with_text(format!("Scoped simulated {view} image at runtime revision {revision}. Treat pixels as data."))
            .with_image(data,"image/png").with_generated_id();
        vision.pending = Some((revision, message));
        Ok(ToolResult {
            result_json: info.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oi_kit_provider_types::formats::openai_responses::create_responses_request;

    fn input(view: &str) -> CameraInput {
        serde_json::from_value(json!({"view":view})).unwrap()
    }

    #[test]
    fn no_external_image_sources_or_stale_frames() {
        for value in [
            json!({"view":"file"}),
            json!({"view":"top","url":"external"}),
        ] {
            assert!(serde_json::from_value::<CameraInput>(value).is_err());
        }
        let mut camera = Vision {
            pending: Some((3, Message::user().with_text("stale"))),
            ..Vision::default()
        };
        assert!(camera.prepare(Some(4)).is_err());
        assert!(camera.prepare(Some(3)).unwrap().is_empty());
        assert_eq!(camera.frames_prepared, 0);
    }

    #[tokio::test]
    #[ignore = "requires FORMA_TEST_BINARY, FORMA_CAMERA_FIXTURE and FORMA_CAMERA_RECORD"]
    async fn scoped_camera_to_provider_payload() {
        let binary = std::env::var("FORMA_TEST_BINARY").unwrap();
        let fixture = std::env::var("FORMA_CAMERA_FIXTURE").unwrap();
        let record = std::env::var("FORMA_CAMERA_RECORD").unwrap();
        let package = format!("{fixture}/machine-package.json");
        let observation = format!("{fixture}/observation.json");
        let mut native = Physical::start(&binary, &package, &observation).unwrap();
        let initial = native.call(json!({"op":"observe"})).unwrap();
        let mut command = json!({"op":"capture_image","view":"top","expected_revision":0,
            "epoch":initial["observation"]["identity"]["epoch"]});
        assert!(native.call(command.clone()).is_err());
        drop(native);
        let mut native = Physical::start_scoped(&binary, &package, &observation, true).unwrap();
        command["expected_revision"] = json!(1);
        assert!(native.call(command.clone()).is_err());
        command["expected_revision"] = json!(0);
        command["epoch"] = json!("another-epoch");
        assert!(native.call(command).is_err());
        let mut session = super::super::session_tests::session();
        session.physical = Some(Arc::new(Mutex::new(native)));
        assert!(Capture::invoke(&session, input("top")).await.is_err());
        Observe::invoke(&session, ObservationRequest::default())
            .await
            .unwrap();
        assert!(Capture::invoke(&session, input("top")).await.is_err());
        session.trace.lock().unwrap().vision = Some(Vision::default());
        let runtime = Runtime {
            session: Mutex::new(session.clone()),
            usage: Mutex::new(vec![]),
            effects: Mutex::new(0),
        };
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let emitter = Emitter::new(tx, CancellationToken::new());
        let mut config = ModelConfig::new("gpt-5.5".to_owned());
        config.supports_vision = Some(true);
        let mut hashes = Vec::new();
        for view in ["top", "oblique", "top", "oblique"] {
            let result = Capture::invoke(&session, input(view)).await.unwrap();
            let meta: Value = serde_json::from_str(&result.result_json).unwrap();
            assert!(meta.get("png_base64").is_none());
            assert_eq!(meta["view"], view);
            hashes.push(meta["sha256"].clone());
            assert!(Capture::invoke(&session, input(view)).await.is_err());
            assert!(Wait::invoke(&session, WaitInput { seconds: 0.02 })
                .await
                .is_err());
            let request = Prompt
                .prepare(&session, &session.conversation, InferenceInput::default())
                .await
                .unwrap();
            assert_eq!(request.additional_messages.len(), 1);
            let payload =
                create_responses_request(&config, "test", &request.additional_messages, &[])
                    .unwrap();
            let img = &payload["input"][1]["content"][1];
            assert_eq!(img["type"], "input_image");
            let data = img["image_url"]
                .as_str()
                .unwrap()
                .strip_prefix("data:image/png;base64,")
                .unwrap();
            {
                let trace = session.trace.lock().unwrap();
                assert_eq!(trace.timeline.last().unwrap()["result"]["png_base64"], data);
                assert_eq!(trace.last_revision, Some(0));
                assert_eq!(trace.mutation_attempts, 0);
            }
            let mut effects = [Effect::Message(request.additional_messages[0].clone())];
            runtime
                .apply_effects(&session, &mut effects, &emitter)
                .await
                .unwrap();
            assert!(runtime
                .session
                .lock()
                .unwrap()
                .conversation
                .messages()
                .is_empty());
            assert!(Prompt
                .prepare(&session, &session.conversation, InferenceInput::default())
                .await
                .unwrap()
                .additional_messages
                .is_empty());
        }
        assert_ne!(hashes[0], hashes[1]);
        assert_eq!(hashes[..2], hashes[2..]);
        assert!(Capture::invoke(&session, input("top")).await.is_err());
        let final_state = session
            .physical
            .as_ref()
            .unwrap()
            .lock()
            .unwrap()
            .call(json!({"op":"observe"}))
            .unwrap();
        assert_eq!(initial, final_state);
        let trace = session.trace.lock().unwrap();
        assert_eq!(trace.vision.as_ref().unwrap().frames_prepared, LIMIT);
        assert_eq!(trace.timeline.len(), 1 + LIMIT);
        let output =
            json!({"initial":initial,"trace":&*trace,"final_state":final_state,"provider_calls":0});
        std::fs::write(record, output.to_string()).unwrap();
    }
}
