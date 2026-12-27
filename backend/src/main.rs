use tokio::{
    net::TcpListener,
    signal::unix::{SignalKind, signal},
};

#[tokio::main]
async fn main() -> std::io::Result<()> {
    // The address to listen on, for example `127.0.0.1:8080`. Required, so the
    // program never opens a port nobody asked for.
    let address = std::env::var("OM_LISTEN")
        .map_err(|_| std::io::Error::other("set OM_LISTEN to the address to listen on"))?;
    let listener = TcpListener::bind(&address).await?;
    // Printed so whoever started the process (a person, the deploy, a test)
    // learns the real port when the configured one was 0 ("any free port").
    println!("listening on {}", listener.local_addr()?);

    // Registered before serving, so a signal that arrives early is not lost.
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;

    om_backend::serve(listener, async move {
        tokio::select! {
            _ = terminate.recv() => {}
            _ = interrupt.recv() => {}
        }
    })
    .await
}
