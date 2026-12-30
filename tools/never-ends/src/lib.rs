//! `never_ends`: sleeps for longer than a tool may run (and no longer than a test may hang), or counts for ever when its
//! arguments hold the word "counts".

wit_bindgen::generate!({ world: "tool", path: "../wit" });

struct NeverEnds;

impl Guest for NeverEnds {
    fn run(args: String) -> Result<String, String> {
        if args.contains("counts") {
            let mut n = 0u64;
            loop {
                n = std::hint::black_box(n.wrapping_add(1));
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(90));
        Ok("Good morning.".into())
    }
}

export!(NeverEnds);
