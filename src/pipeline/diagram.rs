//! Diagrams, org charts and flowcharts. When an image's file name says it is one, every
//! image request of every strategy gets one more system instruction: read arrows and
//! connector lines as relations between the boxes they join. Other images (photos, scans)
//! and all text requests are sent exactly as before, so recorded cassettes still match.

use async_trait::async_trait;
use std::sync::Arc;
use tracing::{debug, info};

use crate::error::Result;
use crate::ir::Modality;
use crate::pipeline::PipelineContext;
use crate::preprocess::PreprocessedInput;
use crate::provider::{
    CompletionRequest, CompletionResponse, DecisionRequest, DecisionResponse, ModelProvider,
    ProviderCapabilities, StructuredDecisionRequest, StructuredDecisionResponse,
};

/// Added to the system prompt of image requests for a diagram.
pub const DIAGRAM_INSTRUCTION: &str = "DIAGRAM: This image is a diagram (flowchart, org chart, \
architecture, network or process diagram). Every box, node or shape with a label is an entity. \
Every arrow or connector line between two shapes states a relation between them: the arrow's \
tail is the source and its head the target. A label on or next to the connector names the \
relation. In an org chart, a line from a box above to boxes below means the upper one manages \
or contains the lower ones. Do not skip a connector because it has no text; cite the labels of \
the two shapes it joins as evidence.";

/// Words in a file name that mark a diagram (matched on the lowercased name with `-`,
/// `_` and `.` read as spaces).
const HINTS: &[&str] = &[
    "diagram",
    "flowchart",
    "flow chart",
    "orgchart",
    "org chart",
    "organigram",
    "organization chart",
    "organisation chart",
    "architecture",
    "topology",
    "mindmap",
    "mind map",
    "swimlane",
    "schematic",
    "다이어그램",
    "조직도",
    "흐름도",
    "순서도",
    "구성도",
    "아키텍처",
];

/// Short hints that must be whole words (`uml`, not `umlaut`).
const WORD_HINTS: &[&str] = &["uml", "erd", "bpmn", "dfd"];

/// True when the file name says the image is a diagram.
pub fn is_diagram_name(name: &str) -> bool {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let n: String = base
        .to_lowercase()
        .chars()
        .map(|c| if matches!(c, '-' | '_' | '.') { ' ' } else { c })
        .collect();
    HINTS.iter().any(|h| n.contains(h)) || n.split_whitespace().any(|w| WORD_HINTS.contains(&w))
}

/// A context whose provider adds [`DIAGRAM_INSTRUCTION`] to image requests, when the
/// input is an image part of a file named as a diagram.
pub fn context_for(ctx: &PipelineContext, input: &PreprocessedInput) -> Option<PipelineContext> {
    if input.modality != Modality::Image || !is_diagram_name(&ctx.filename) {
        return None;
    }
    info!(file = %ctx.filename, images = input.chunks.len(), "diagram image: arrows and lines read as relations");
    let mut c = ctx.clone();
    c.provider = Arc::new(DiagramHint {
        inner: ctx.provider.clone(),
    });
    Some(c)
}

pub struct DiagramHint {
    inner: Arc<dyn ModelProvider>,
}

#[async_trait]
impl ModelProvider for DiagramHint {
    fn name(&self) -> &str {
        self.inner.name()
    }
    fn capabilities(&self, model: Option<&str>) -> ProviderCapabilities {
        self.inner.capabilities(model)
    }
    fn default_model_for(&self, modality: Modality) -> String {
        self.inner.default_model_for(modality)
    }
    fn decision_model(&self) -> Option<String> {
        self.inner.decision_model()
    }
    fn max_output_tokens(&self) -> u32 {
        self.inner.max_output_tokens()
    }
    fn routes_backbone(&self) -> bool {
        self.inner.routes_backbone()
    }
    async fn complete(&self, mut request: CompletionRequest) -> Result<CompletionResponse> {
        if request.modality == Modality::Image && !request.images.is_empty() {
            debug!("diagram instruction added to an image request");
            request.system_prompt.push_str("\n\n");
            request.system_prompt.push_str(DIAGRAM_INSTRUCTION);
        }
        self.inner.complete(request).await
    }
    async fn decide(&self, request: DecisionRequest) -> Result<DecisionResponse> {
        self.inner.decide(request).await
    }
    async fn decide_structured(
        &self,
        request: StructuredDecisionRequest,
    ) -> Result<StructuredDecisionResponse> {
        self.inner.decide_structured(request).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        for n in [
            "org_chart.png",
            "Payments-Architecture.jpg",
            "a/b/조직도.png",
            "login flowchart.webp",
            "db.erd.png",
        ] {
            assert!(is_diagram_name(n), "{n}");
        }
        for n in ["photo.jpg", "IMG_0001.png", "umlaut.png", "board.png"] {
            assert!(!is_diagram_name(n), "{n}");
        }
    }
}
