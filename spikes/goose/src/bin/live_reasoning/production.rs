//! Optional advisory resource search. Never dispatches or changes inventory.
use super::*;

#[derive(Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ProposalInput {
    /// JSON object with machines (array of IDs), stock and goal (resource to positive integer),
    /// operations (array of {id,machine,inputs,outputs,tools?} with quantity maps) and state_limit (1..512).
    order_json: String,
}

pub(super) struct Plan;

impl ToolBase for Plan {
    type Parameter = ProposalInput;
    type Output = ToolResult;
    type Error = ErrorData;
    fn name() -> Cow<'static, str> {
        "plan_production".into()
    }
    fn description() -> Option<Cow<'static, str>> {
        Some("Read-only shortest batch search over your proposed resource model. Use measured available stock, declared machines and exact desired quantities. Tools are reusable. The result neither verifies physics nor authorizes motion. Observe and reassess after each operation.".into())
    }
}

impl AsyncTool<Session> for Plan {
    async fn invoke(session: &Session, input: ProposalInput) -> Result<ToolResult, ErrorData> {
        let mut trace = session.trace.lock().unwrap();
        trace.consume(session, false)?;
        let revision = trace
            .last_revision
            .ok_or_else(|| ErrorData::internal_error("Observe before resource planning", None))?;
        if input.order_json.len() > 16384 {
            return Err(ErrorData::invalid_params("Resource model too large", None));
        }
        let order: forma_core::production::Order = serde_json::from_str(&input.order_json)
            .map_err(|e| ErrorData::invalid_params(e.to_string(), None))?;
        if order.state_limit > 512 {
            return Err(ErrorData::invalid_params("State limit exceeds 512", None));
        }
        let plan = order
            .plan()
            .map_err(|e| ErrorData::invalid_params(e.to_string(), None))?;
        let result = json!({"proposal":plan,"executed":false,"hypothetical":true,"runtime_revision":revision});
        trace
            .timeline
            .push(json!({"tool":"plan_production","order_json":input.order_json,"result":result}));
        Ok(ToolResult {
            result_json: result.to_string(),
        })
    }
}
