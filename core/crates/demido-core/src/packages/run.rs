//! Running a tool's component (DECISIONS C9): Wasmtime, with WASI granting nothing, a time and a memory limit,
//! and the interface's four host calls answered only as far as the tool's manifest asks.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use wasmtime::component::{Component, HasSelf, Linker, ResourceTable};
use wasmtime::{Config, Engine, ResourceLimiter, Store};
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};

use super::Asks;

wasmtime::component::bindgen!({
    world: "tool",
    path: "../../../tools/wit",
    // What waits is waited for beside the clock and the person's Stop, never instead of them.
    imports: { "demido:tool/host.fetch": async },
    exports: { default: async },
});

/// How long a tool may run, whether it counts or waits.
const MOST_TIME: Duration = Duration::from_secs(30);
/// What all of its memories and tables may take together.
const MOST_MEMORY: usize = 256 << 20;
/// What one place in a table takes, about.
const A_PLACE: usize = 16;
/// How many memories, tables and instances of its modules it may have.
const MOST_PARTS: usize = 10;
/// How much of a file a tool is given.
const MOST_FILE: u64 = 2_000_000;

pub struct Runtime {
    engine: Engine,
}

impl Runtime {
    pub fn new() -> Self {
        let mut config = Config::new();
        config.wasm_component_model(true).epoch_interruption(true);
        let engine = Engine::new(&config).expect("Wasmtime can be set up");
        // The clock by which a tool that only counts lets go now and then, so that it can be ended.
        let ticking = engine.clone();
        std::thread::Builder::new()
            .name("demido-tools-epoch".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_millis(100));
                    ticking.increment_epoch();
                }
            })
            .expect("a thread can be started");
        Self { engine }
    }

    /// Compiles a component: one that is not valid WebAssembly is refused.
    pub fn compile(&self, wasm: &[u8]) -> Result<Component, String> {
        Component::new(&self.engine, wasm).map_err(|e| e.to_string())
    }
}

impl Default for Runtime {
    fn default() -> Self {
        Self::new()
    }
}

/// What a tool's host calls may reach, in the session it runs for.
pub struct Ground {
    pub asks: Asks,
    pub folder: Option<PathBuf>,
    pub web: Arc<crate::web::Web>,
    pub handle: tokio::runtime::Handle,
    /// The person stopped it.
    pub stop: Arc<AtomicBool>,
}

impl Ground {
    /// Whether a site is one of those the tool asked for, or a part of one.
    fn reaches(&self, host: &str) -> bool {
        self.asks.network.iter().any(|h| host == *h || host.ends_with(&format!(".{h}")))
    }
}

/// What a tool took of this computer's memory. Wasmtime's own limit is for each memory by itself, and a tool may have
/// several.
#[derive(Default)]
struct Took(usize);

impl Took {
    fn more(&mut self, bytes: Option<usize>) -> wasmtime::Result<bool> {
        let all = bytes.and_then(|b| self.0.checked_add(b)).filter(|all| *all <= MOST_MEMORY);
        self.0 = all.unwrap_or(self.0);
        Ok(all.is_some())
    }
}

impl ResourceLimiter for Took {
    fn memory_growing(&mut self, now: usize, wanted: usize, _: Option<usize>) -> wasmtime::Result<bool> {
        self.more(wanted.checked_sub(now))
    }
    fn table_growing(&mut self, now: usize, wanted: usize, _: Option<usize>) -> wasmtime::Result<bool> {
        self.more(wanted.checked_sub(now).and_then(|n| n.checked_mul(A_PLACE)))
    }
    fn instances(&self) -> usize {
        MOST_PARTS
    }
    fn tables(&self) -> usize {
        MOST_PARTS
    }
    fn memories(&self) -> usize {
        MOST_PARTS
    }
}

struct State {
    wasi: WasiCtx,
    table: ResourceTable,
    took: Took,
    ground: Ground,
    log: Vec<String>,
    /// Files it wrote, for the step's record.
    wrote: Vec<String>,
}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView { ctx: &mut self.wasi, table: &mut self.table }
    }
}

impl State {
    fn in_folder(&self, path: &str) -> Result<crate::tools::files::Placed, String> {
        let folder = self.ground.folder.as_deref().ok_or("this session has no folder")?;
        crate::places::fit_for_a_model(folder)?;
        crate::tools::files::placed(folder, path)
    }
}

impl demido::tool::host::Host for State {
    fn log(&mut self, message: String) {
        if self.log.len() < 50 {
            self.log.push(message.chars().take(300).collect());
        }
    }

    async fn fetch(&mut self, url: String) -> Result<String, String> {
        let host_of = |url: &url::Url| url.host_str().unwrap_or_default().to_ascii_lowercase();
        let host = host_of(&crate::web::guard::address(&url)?);
        if !self.ground.reaches(&host) {
            return Err(format!("this tool may read only from {}, not {host}", if self.ground.asks.network.is_empty() { "nowhere".to_string() } else { self.ground.asks.network.join(", ") }));
        }
        let read = self.ground.web.read(&url, "", false, &self.ground.stop).await?;
        // A page may lead on to another site, which the person never heard of.
        match url::Url::parse(&read.address).map(|at| host_of(&at)) {
            Ok(at) if self.ground.reaches(&at) => Ok(read.gave),
            _ => Err(format!("{host} led on to another site, and this tool may read only from {}", self.ground.asks.network.join(", "))),
        }
    }

    fn read_file(&mut self, path: String) -> Result<String, String> {
        // Only what it asked for opens the folder: anything else, an empty word included, does not.
        if !matches!(self.ground.asks.folder.as_str(), "read" | "write") {
            return Err("this tool did not ask for the folder".into());
        }
        let file = self.in_folder(&path)?;
        let mut text = String::new();
        use std::io::Read;
        file.folder.open(&file.at).map_err(|_| format!("there is no file {path} in the folder"))?.take(MOST_FILE).read_to_string(&mut text).map_err(|_| format!("{path} is not text"))?;
        Ok(text)
    }

    fn write_file(&mut self, path: String, text: String) -> Result<(), String> {
        if self.ground.asks.folder != "write" {
            return Err("this tool did not ask to change files".into());
        }
        let file = self.in_folder(&path)?;
        // A tool cannot ask the person, and these are changed only with their yes.
        if self.ground.folder.as_deref().is_some_and(|folder| crate::tools::files::obeyed(folder, &path)) {
            return Err(format!("{path} is a file that other programs run or obey, and an installed tool does not change those"));
        }
        file.folder.write(&file.at, text.as_bytes()).map_err(|e| e.to_string())?;
        self.wrote.push(path);
        Ok(())
    }
}

/// What a run gave: the text for the model, the lines it logged, the files it wrote.
pub struct Ran {
    pub gave: Result<String, String>,
    pub log: Vec<String>,
    pub wrote: Vec<String>,
}

/// Runs a tool's `run` with the model's arguments. On a thread of its own, never one of the runtime's: it may count for
/// as long as it is let.
pub fn run(runtime: &Runtime, wasm: &[u8], args: &str, ground: Ground) -> Ran {
    run_for(runtime, wasm, args, ground, MOST_TIME)
}

pub(super) fn run_for(runtime: &Runtime, wasm: &[u8], args: &str, ground: Ground, most: Duration) -> Ran {
    let failed = |why: String| Ran { gave: Err(why), log: Vec::new(), wrote: Vec::new() };
    let component = match runtime.compile(wasm) {
        Ok(c) => c,
        Err(e) => return failed(format!("the tool could not be loaded ({e})")),
    };
    let mut linker: Linker<State> = Linker::new(&runtime.engine);
    // WASI is there because Rust's standard library asks for it, and it grants nothing: no files, no environment,
    // no arguments, no network.
    if let Err(e) = wasmtime_wasi::p2::add_to_linker_async(&mut linker) {
        return failed(format!("the tool could not be set up ({e})"));
    }
    if let Err(e) = Tool::add_to_linker::<State, HasSelf<State>>(&mut linker, |s| s) {
        return failed(format!("the tool could not be set up ({e})"));
    }
    let (handle, stop) = (ground.handle.clone(), ground.stop.clone());
    let state = State { wasi: WasiCtx::builder().build(), table: ResourceTable::new(), took: Took::default(), ground, log: Vec::new(), wrote: Vec::new() };
    let mut store = Store::new(&runtime.engine, state);
    store.limiter(|s| &mut s.took);
    store.set_epoch_deadline(1);
    store.epoch_deadline_async_yield_and_update(1);
    let gave = handle.block_on(async {
        let runs = async {
            let tool = Tool::instantiate_async(&mut store, &component, &linker).await.map_err(|e| format!("the tool could not be started ({e})"))?;
            tool.call_run(&mut store, args).await.unwrap_or_else(|trap| Err(format!("the tool failed ({trap})")))
        };
        tokio::select! {
            biased;
            () = crate::stopping::stopped(&stop) => Err("the person stopped it".to_string()),
            () = tokio::time::sleep(most) => Err(format!("the tool ran for longer than {} seconds and was stopped", most.as_secs())),
            gave = runs => gave,
        }
    });
    let state = store.into_data();
    Ran { gave, log: state.log, wrote: state.wrote }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tools_memories_are_counted_together() {
        let hundred_mb = 100 << 20;
        let mut took = Took::default();
        assert!(took.memory_growing(0, hundred_mb, None).unwrap());
        assert!(took.memory_growing(0, hundred_mb, None).unwrap(), "a second memory fits beside the first");
        assert!(!took.memory_growing(0, hundred_mb, None).unwrap(), "a third is more than a tool may have in all");
    }
}
