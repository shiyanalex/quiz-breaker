pub mod engine;
pub mod parse;
pub mod prompts;
pub mod providers;

pub use engine::{SolveRequest, SolveUpdate, TriviaEngine};
pub use parse::parse_answer;
pub use providers::{
    build_http_client, build_http_client_with_proxy, cached_openrouter_catalog,
    fetch_openrouter_catalog, fuzzy_match_score, is_mandatory_reasoning, probe_model_slot,
    search_openrouter_catalog, OpenRouterCatalogEntry, ProbeOutcome,
};
