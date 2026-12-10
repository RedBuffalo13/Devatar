//! Live-network smoke test — run explicitly with:
//! cargo test -p avatar-local --test live_search -- --ignored
//! Not part of the default gate: it depends on the network and Bing's markup.

#[test]
#[ignore = "live network test"]
fn bing_search_returns_real_results() {
    let results = avatar_local::search::bing_search("rust programming language", 5)
        .expect("bing search should succeed");
    assert!(!results.is_empty());
    for result in &results {
        println!("{} -> {}", result.title, result.url);
        assert!(result.url.starts_with("http"));
    }
}
