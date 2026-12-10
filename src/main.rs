use tower_lsp::{LspService, Server};

use crate::server::QuickshellLanguageServer;

#[rust_analyzer::completions(ignore_flyimport)]
mod doc_state;
mod docs;
mod handlers;
mod qml;
#[rust_analyzer::completions(ignore_flyimport)]
mod registry;
mod resolver;
mod server;
mod ts_kinds;

#[tokio::main]
async fn main() {
    let stdin = tokio::io::stdin();
    let stdout = tokio::io::stdout();

    let (service, socket) = LspService::new(|client| QuickshellLanguageServer::new(client));
    Server::new(stdin, stdout, socket).serve(service).await;
}
