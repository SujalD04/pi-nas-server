use axum::response::Html;

const INDEX_HTML: &str = include_str!("../web/index.html");

/// GET / — serves the embedded single-file drag-and-drop dashboard.
pub async fn index() -> Html<&'static str> {
    Html(INDEX_HTML)
}
