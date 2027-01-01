//! The description of the API (docs/api/openapi.json) is generated from the
//! routes. These tests keep the copy in the repository current and check
//! what generation alone cannot.
//!
//! The HTTP tests in the other files add one more check: every status they
//! receive must be mentioned here (`assert_documented`).

use serde_json::Value;

const KEPT: &str = include_str!("../../docs/api/openapi.json");

fn document() -> Value {
    serde_json::from_str(&om_backend::openapi()).unwrap()
}

/// Every operation as (method, path, description of the operation).
fn operations() -> Vec<(String, String, Value)> {
    let document = document();
    let mut operations = Vec::new();
    for (path, methods) in document["paths"].as_object().unwrap() {
        for (method, operation) in methods.as_object().unwrap() {
            operations.push((method.to_uppercase(), path.clone(), operation.clone()));
        }
    }
    operations
}

#[test]
fn the_copy_in_the_repository_is_current() {
    assert!(
        om_backend::openapi() == KEPT,
        "docs/api/openapi.json is out of date: run `cargo run -- openapi > ../docs/api/openapi.json` in backend/"
    );
}

/// What sits between the two markers in the page: the description itself.
fn description_inside(page: &str) -> &str {
    let start = "<script id=\"openapi\" type=\"application/json\">";
    let after = &page[page.find(start).unwrap() + start.len()..];
    &after[..after.find("</script>").unwrap()]
}

#[test]
fn the_page_in_the_repository_is_current() {
    assert!(
        om_backend::api_page() == include_str!("../../docs/api/index.html"),
        "docs/api/index.html is out of date: run `cargo run -- api-page > ../docs/api/index.html` in backend/"
    );
}

#[test]
fn the_page_carries_the_whole_description() {
    let page = om_backend::api_page();

    let carried: Value = serde_json::from_str(description_inside(&page)).unwrap();

    assert_eq!(carried, document());
}

#[test]
fn the_page_forbids_every_network_request() {
    let page = om_backend::api_page();

    assert!(page.contains("default-src 'none'"));
    assert!(page.contains("connect-src 'none'"));
    assert!(!page.contains("http://"));
    // The only addresses in the page are the server's own, inside the
    // description, and none is loaded as a script, style, image or font.
    for loaded in ["src=\"http", "href=\"http", "url(http"] {
        assert!(!page.contains(loaded), "the page loads something: {loaded}");
    }
}

#[test]
fn the_script_that_draws_the_page_is_the_version_that_was_reviewed() {
    use sha2::{Digest, Sha256};

    let digest = Sha256::digest(include_bytes!("../../docs/api/scalar.js"));
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();

    // @scalar/api-reference 1.89.0, dist/browser/standalone.js. Replacing
    // the file is a deliberate upgrade: change this with it.
    assert_eq!(
        hex,
        "022dce79c4b43771ac3cc1e2e258c6c6267eab683aaa00369e9a358aa7ba1ecd"
    );
}

#[test]
fn it_describes_exactly_the_routes_that_exist() {
    let mut routes: Vec<String> = operations()
        .into_iter()
        .map(|(method, path, _)| format!("{method} {path}"))
        .collect();
    routes.sort();

    assert_eq!(
        routes,
        [
            "DELETE /session",
            "GET /blobs/{hash}",
            "GET /entries",
            "GET /health",
            "GET /scopes",
            "GET /session",
            "GET /usage",
            "POST /entries",
            "POST /entries/{id}/reading",
            "POST /session",
            "PUT /blobs/{hash}",
            "PUT /entries/{id}/description",
            "PUT /entries/{id}/document",
        ]
    );
}

#[test]
fn everything_but_health_and_sign_in_is_marked_as_needing_a_session() {
    for (method, path, operation) in operations() {
        let open = matches!(
            (method.as_str(), path.as_str()),
            ("GET", "/health") | ("POST", "/session")
        );
        let needs_session = operation["security"] == serde_json::json!([{ "session": [] }]);
        let admits_refusal = operation["responses"].get("401").is_some();

        assert_eq!(needs_session, !open, "{method} {path}");
        if needs_session {
            assert!(admits_refusal, "{method} {path} does not mention 401");
        }
    }
    assert_eq!(
        document()["components"]["securitySchemes"]["session"],
        serde_json::json!({ "type": "http", "scheme": "bearer" })
    );
}

#[test]
fn every_route_is_explained_in_words() {
    for (method, path, operation) in operations() {
        for field in ["summary", "description"] {
            let text = operation[field].as_str().unwrap_or_default();
            assert!(text.len() > 5, "{method} {path} has no {field}");
        }
        for (status, response) in operation["responses"].as_object().unwrap() {
            let text = response["description"].as_str().unwrap_or_default();
            assert!(
                !text.is_empty(),
                "{method} {path} {status} is not explained"
            );
        }
    }
}
