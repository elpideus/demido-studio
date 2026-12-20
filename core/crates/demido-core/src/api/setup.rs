//! A first run, from nothing to a first answer (DECISIONS F31): what this computer still lacks before a model can
//! answer, and the first model for it. The window's "Getting started" and `demido setup` both read and start it here.

use super::*;
use crate::hub::{Download, HubQuant};

/// The first models, best first, each with the size of it Demido measured: the four test models' line of research
/// notes 13 to 66 (tools, charts, strategies, naming, dictation, sight) was measured on these, and Qwen3 4B did best
/// throughout. The first of them whose file fits this computer is offered; anything else is a search away in Models.
const FIRST: [(&str, &str, &str); 3] = [
    ("Qwen/Qwen3-4B-GGUF", "Q4_K_M", "Qwen3 4B did best in every one of Demido's own measurements, and fits this computer."),
    ("Qwen/Qwen3-1.7B-GGUF", "Q8_0", "Qwen3 1.7B is the best of Demido's measured models that fits this computer."),
    ("Qwen/Qwen3-0.6B-GGUF", "Q8_0", "Qwen3 0.6B is small enough for this computer; a larger model would answer better."),
];

#[derive(Serialize, ToSchema)]
pub(super) struct RuntimeStep {
    /// A build of the runtime is installed.
    installed: bool,
    /// The installation under way.
    installing: Option<Progress>,
    /// What would be installed: the recommended build, by its id, name and size in bytes.
    offer: Option<OfferFacts>,
    /// Why nothing can be offered (no network, the publisher not answering).
    problem: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct OfferFacts {
    id: String,
    name: String,
    why: String,
    size: u64,
}

#[derive(Serialize, ToSchema)]
pub(super) struct FirstModel {
    /// `owner/name` on Hugging Face.
    repo: String,
    /// Its file, by quantization.
    quant: String,
    /// What it will be called in the models folder.
    local_id: String,
    /// Its download, in bytes.
    size: u64,
    /// Why this one, in a sentence.
    why: String,
}

#[derive(Serialize, ToSchema)]
pub(super) struct Plan {
    runtime: RuntimeStep,
    /// How many models are in the models folder.
    models: usize,
    /// Offered only while the folder is empty.
    first_model: Option<FirstModel>,
    /// Why no first model can be offered.
    first_model_problem: Option<String>,
    /// A model being downloaded.
    downloading: Option<Download>,
    /// A runtime is installed and a model is there: a session can be started.
    ready: bool,
}

/// The first of [`FIRST`] that fits, with its quantization, or the reason none can be offered.
async fn first_model(app: &App) -> std::result::Result<FirstModel, String> {
    let machine = app.machine().await;
    let mut last = String::new();
    for (repo, wanted, why) in FIRST {
        match app.hub.detail(repo, machine).await {
            Ok(detail) => {
                if let Some(q) = pick(&detail.quants, wanted) {
                    return Ok(FirstModel { repo: repo.into(), quant: q.name.clone(), local_id: q.local_id.clone(), size: q.size, why: why.into() });
                }
            }
            Err(e) => last = e.to_string(),
        }
    }
    Err(if last.is_empty() { "None of Demido's first models fits this computer. Look for a smaller one in Models.".into() } else { format!("Hugging Face could not be asked: {last}") })
}

/// Of a model's files, the size Demido measured, else the one its page recommends here, as long as it fits.
fn pick<'a>(quants: &'a [HubQuant], wanted: &str) -> Option<&'a HubQuant> {
    let fits = |q: &&HubQuant| q.fits == "fits";
    quants.iter().filter(fits).find(|q| q.name == wanted).or_else(|| quants.iter().filter(fits).find(|q| q.recommended))
}

async fn plan(app: &App) -> Result<Plan> {
    let runtimes = app.runtimes.clone();
    let status = tokio::task::spawn_blocking(move || runtimes.status()).await.expect("listing a folder does not panic");
    let installed = !status.installed.is_empty();
    let (offer, problem) = if installed || status.installing.is_some() {
        (None, None)
    } else {
        match app.runtimes.available(app.advice().await, false).await {
            Ok(a) => (
                a.offers.iter().find(|o| o.recommended).or(a.offers.first()).map(|o| OfferFacts {
                    id: o.id.clone(),
                    name: o.name.clone(),
                    why: o.why.clone(),
                    size: o.size + if o.needs_extra { o.extra_size } else { 0 },
                }),
                None,
            ),
            Err(e) => (None, Some(e.to_string())),
        }
    };
    let models = app.engine.list().await?.models.len();
    let downloading = app.hub.downloads().into_iter().find(|d| matches!(d.state.as_str(), "waiting" | "downloading"));
    let (first_model, first_model_problem) = if models > 0 {
        (None, None)
    } else {
        match first_model(app).await {
            Ok(m) => (Some(m), None),
            Err(e) => (None, Some(e)),
        }
    };
    Ok(Plan { ready: installed && models > 0, runtime: RuntimeStep { installed, installing: status.installing, offer, problem }, models, first_model, first_model_problem, downloading })
}

/// What a first run still needs before a model can answer here: the model runtime, a model, and which first model
/// suits this computer (asked of Hugging Face, kept an hour, only while the models folder is empty).
#[utoipa::path(get, path = "/api/v1/setup", tag = "system", responses((status = 200, body = Plan), (status = 401, body = Problem)))]
pub(super) async fn setup_plan(State(app): State<App>) -> Result<Json<Plan>> {
    Ok(Json(plan(&app).await?))
}

#[derive(Deserialize, ToSchema, Default)]
pub(super) struct SetupAsked {
    /// Install the recommended runtime when none is installed. Left out: yes.
    runtime: Option<bool>,
    /// Download the first model when the models folder is empty. Left out: yes.
    model: Option<bool>,
}

/// Starts what is missing: the recommended runtime, the first model, or both at once. Answers at once with the plan;
/// progress comes on the event stream as each one's own does (`runtime.install.progress`, the download's).
#[utoipa::path(post, path = "/api/v1/setup", tag = "system", request_body = SetupAsked, responses((status = 202, body = Plan), (status = 401, body = Problem)))]
pub(super) async fn setup_start(State(app): State<App>, body: Option<Json<SetupAsked>>) -> Result<(StatusCode, Json<Plan>)> {
    let asked = body.map(|Json(b)| b).unwrap_or_default();
    let now = plan(&app).await?;
    if asked.runtime.unwrap_or(true) && !now.runtime.installed && now.runtime.installing.is_none() {
        let advice = app.advice().await.clone();
        let available = app.runtimes.available(&advice, false).await?;
        if let Some(offer) = available.offers.iter().find(|o| o.recommended).or(available.offers.first()).cloned() {
            let runtimes = app.runtimes.clone();
            tokio::spawn(async move {
                // The outcome is written to the log by `install` itself.
                let _ = runtimes.install(&advice, &offer.id, offer.needs_extra).await;
            });
        }
    }
    if asked.model.unwrap_or(true)
        && now.downloading.is_none()
        && let Some(m) = &now.first_model
    {
        let machine = app.machine().await;
        app.hub.start_with(&m.repo, &m.quant, None, machine).await?;
    }
    // A moment for the installation to show itself as under way.
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    Ok((StatusCode::ACCEPTED, Json(plan(&app).await?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quant(name: &str, fits: &str, recommended: bool) -> HubQuant {
        HubQuant { name: name.into(), files: vec![], size: 1, needs_mb: 1, fits: fits.into(), recommended, on_disk: false, local_id: name.into() }
    }

    #[test]
    fn the_first_model_is_the_size_measured_if_it_fits_else_the_one_recommended() {
        let both = [quant("Q8_0", "fits", true), quant("Q4_K_M", "fits", false)];
        assert_eq!(pick(&both, "Q4_K_M").unwrap().name, "Q4_K_M", "the size Demido measured, though the page recommends another");
        let slow = [quant("Q8_0", "fits", true), quant("Q4_K_M", "slow", false)];
        assert_eq!(pick(&slow, "Q4_K_M").unwrap().name, "Q8_0", "what does not fit gives way to what the page recommends");
        let none = [quant("Q8_0", "no", true), quant("Q4_K_M", "slow", false)];
        assert!(pick(&none, "Q4_K_M").is_none(), "nothing that does not fit is offered: the next, smaller model is asked for");
        assert!(FIRST.iter().all(|(repo, _, why)| repo.ends_with("-GGUF") && !why.is_empty()), "every first model is a GGUF repository, with a reason");
    }
}
