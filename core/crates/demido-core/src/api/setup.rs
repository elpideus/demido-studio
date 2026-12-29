//! A first run, from nothing to a first answer (DECISIONS F31): what this computer still lacks before a model can
//! answer, and the first model for it. The window's "Getting started" and `demido setup` both read and start it here.

use super::*;
use crate::hub::{Download, HubQuant};
use crate::runtime::{Failed, next_offer};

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
    /// A build of the runtime is installed, and starts.
    installed: bool,
    /// The installation under way.
    installing: Option<Progress>,
    /// What would be installed next: the recommended build, or the next one when that does not work here. Also beside
    /// one that starts and has a `caution`, when another may do better.
    offer: Option<OfferFacts>,
    /// Why nothing can be offered (no network, the publisher not answering, every build was tried).
    problem: Option<String>,
    /// The newest one installed, when none of them starts.
    broken: Option<Broken>,
    /// The one in use starts, and something is not as it should be: a build for a graphics card that sees none, so that
    /// models run on the processor.
    caution: Option<String>,
    /// The last installation, when it failed.
    failed: Option<Failed>,
}

/// A runtime that is installed and does not start.
#[derive(Serialize, ToSchema)]
#[schema(as = RuntimeBroken)]
pub(super) struct Broken {
    id: String,
    name: String,
    /// Why, in the program's own words.
    problem: String,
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
    let had = Had::of(&status.installed);
    let (offer, problem) = if had.works() || status.installing.is_some() {
        (None, None)
    } else {
        match app.runtimes.available(app.advice().await, false).await {
            Ok(a) => had.next(&a.offers, &status.installed),
            // One that starts is not made worse by not knowing of another.
            Err(e) => (None, (!had.installed).then(|| e.to_string())),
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
    let runtime = RuntimeStep { installed: had.installed, installing: status.installing, offer, problem, broken: had.broken, caution: had.caution, failed: status.failed };
    Ok(Plan { ready: runtime.installed && models > 0, runtime, models, first_model, first_model_problem, downloading })
}

/// What the runtimes on this computer come to. The engine takes the newest that starts.
struct Had {
    installed: bool,
    broken: Option<Broken>,
    caution: Option<String>,
}

impl Had {
    fn of(installed: &[Installed]) -> Self {
        let starts = installed.iter().find(|i| i.version.is_some());
        let broken = installed.first().filter(|_| starts.is_none()).map(|i| Broken {
            id: i.id.clone(),
            name: i.name.clone(),
            problem: i.problem.clone().unwrap_or_else(|| "It said nothing when it was started.".into()),
        });
        Self { installed: starts.is_some(), broken, caution: starts.and_then(|i| i.caution.clone()) }
    }

    fn works(&self) -> bool {
        self.installed && self.caution.is_none()
    }

    /// What to install next, or why there is nothing.
    fn next(&self, offers: &[crate::runtime::Offer], installed: &[Installed]) -> (Option<OfferFacts>, Option<String>) {
        // One that starts already runs models on the processor: the build for that would do no better.
        let next = next_offer(offers, installed).filter(|o| !self.installed || o.id != "cpu");
        let problem = (next.is_none() && !self.installed)
            .then(|| if installed.is_empty() { "The publisher offers no build for this computer.".into() } else { "Every build for this computer was tried, and none of them starts.".into() });
        (next.map(|o| OfferFacts { id: o.id.clone(), name: o.name.clone(), why: o.why.clone(), size: o.size + if o.needs_extra { o.extra_size } else { 0 } }), problem)
    }
}

/// What a first run still needs before a model can answer here: the model runtime, a model, and which first model
/// suits this computer (asked of Hugging Face, kept an hour, only while the models folder is empty).
#[utoipa::path(get, path = "/api/v1/setup", tag = "system", responses((status = 200, body = Plan), (status = 401, body = Problem)))]
pub(super) async fn setup_plan(State(app): State<App>) -> Result<Json<Plan>> {
    Ok(Json(plan(&app).await?))
}

#[derive(Deserialize, ToSchema, Default)]
pub(super) struct SetupAsked {
    /// Install the runtime offered. Left out: when none that starts is installed.
    runtime: Option<bool>,
    /// Download the first model when the models folder is empty. Left out: yes.
    model: Option<bool>,
}

/// Starts what is missing: the runtime offered, the first model, or both at once. Answers at once with the plan;
/// progress comes on the event stream as each one's own does (`runtime.install.progress`, the download's).
#[utoipa::path(post, path = "/api/v1/setup", tag = "system", request_body = SetupAsked, responses((status = 202, body = Plan), (status = 401, body = Problem)))]
pub(super) async fn setup_start(State(app): State<App>, body: Option<Json<SetupAsked>>) -> Result<(StatusCode, Json<Plan>)> {
    let asked = body.map(|Json(b)| b).unwrap_or_default();
    let now = plan(&app).await?;
    if asked.runtime.unwrap_or(!now.runtime.installed)
        && let Some(next) = &now.runtime.offer
    {
        let advice = app.advice().await.clone();
        let available = app.runtimes.available(&advice, false).await?;
        if let Some(offer) = available.offers.into_iter().find(|o| o.id == next.id) {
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

    /// A build as it is found on this computer: that starts or not, with what it says.
    fn has(backend: &str, version: Option<&str>, problem: Option<&str>, caution: Option<&str>) -> Installed {
        serde_json::from_value(
            json!({ "id": format!("llama.cpp-b1-{backend}"), "runtime": "llama.cpp", "build": "b1", "backend": backend, "name": format!("llama.cpp · {backend}"), "files": [], "checked": true,
            "server": null, "lib_dirs": [], "version": version, "problem": problem, "caution": caution, "installed_at": 1, "size": 1 }),
        )
        .unwrap()
    }

    fn offered(id: &str, recommended: bool) -> crate::runtime::Offer {
        let file = crate::runtime::RemoteFile { name: "x".into(), url: "x".into(), size: 10, sha256: None };
        crate::runtime::Offer { id: id.into(), name: format!("llama.cpp · {id}"), why: "why".into(), recommended, file, extra: vec![], size: 10, extra_size: 5, needs_extra: id.starts_with("cuda") }
    }

    #[test]
    fn a_runtime_that_does_not_start_is_not_installed_and_the_next_one_is_offered() {
        let offers = [offered("cuda-13.5", true), offered("vulkan", false), offered("cpu", false)];
        let next = |installed: &[Installed]| {
            let (offer, problem) = Had::of(installed).next(&offers, installed);
            (offer.map(|o| (o.id, o.size)), problem)
        };
        assert_eq!(next(&[]), (Some(("cuda-13.5".into(), 15)), None), "with the libraries it needs");

        let broken = [has("cuda-13.5", None, Some("libcuda.so.1 is missing."), None)];
        let had = Had::of(&broken);
        assert!(!had.installed && !had.works());
        assert_eq!(had.broken.as_ref().map(|b| (b.name.as_str(), b.problem.as_str())), Some(("llama.cpp · cuda-13.5", "libcuda.so.1 is missing.")));
        assert_eq!(next(&broken), (Some(("vulkan".into(), 10)), None));

        let none = [has("cpu", None, None, None), has("vulkan", None, Some("no"), None), has("cuda-13.5", None, Some("no"), None)];
        assert!(next(&none).0.is_none() && next(&none).1.is_some_and(|p| p.contains("Every build")));

        // One of two that starts is one that is installed.
        let one = [has("vulkan", Some("version: 1"), None, None), broken[0].clone()];
        assert!(Had::of(&one).works() && Had::of(&one).broken.is_none());
    }

    #[test]
    fn a_runtime_that_sees_no_graphics_card_is_said_and_another_offered_unless_that_is_no_better() {
        let blind = [has("cuda-13.5", Some("version: 1"), None, Some("It sees no graphics card."))];
        let had = Had::of(&blind);
        assert!(had.installed && !had.works() && had.broken.is_none());
        assert_eq!(had.caution.as_deref(), Some("It sees no graphics card."));
        assert_eq!(had.next(&[offered("cuda-13.5", true), offered("vulkan", false)], &blind).0.map(|o| o.id).as_deref(), Some("vulkan"));
        let (offer, problem) = had.next(&[offered("cuda-13.5", true), offered("cpu", false)], &blind);
        assert!(offer.is_none() && problem.is_none(), "it runs models on the processor as it is");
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
