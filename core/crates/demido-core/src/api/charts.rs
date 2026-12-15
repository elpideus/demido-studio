//! Charts over the API (DECISIONS L34): a Mermaid chart in, a picture out.

use super::places::blocking;
use super::*;
use crate::charts::{self, Chart, Look};

#[derive(Deserialize, ToSchema)]
pub(super) struct ChartAsked {
    /// The chart, in Mermaid.
    source: String,
    /// The colours it is drawn in. Left out: Demido's own, on a light ground.
    #[serde(default)]
    look: Look,
}

/// Draws a chart written in Mermaid, as an SVG that runs nothing and loads nothing. What a small model often gets wrong
/// is mended first, and `mended` says what. 422 with the reason when it cannot be drawn.
#[utoipa::path(post, path = "/api/v1/charts", tag = "charts", request_body = ChartAsked, responses((status = 200, body = Chart), (status = 422, body = Problem)))]
pub(super) async fn chart_draw(Json(asked): Json<ChartAsked>) -> Result<Json<Chart>> {
    Ok(Json(blocking(move || charts::draw(&asked.source, &asked.look).map(|c| (*c).clone())).await?))
}
