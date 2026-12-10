//! Интеграционные тесты настоящего WebSocket-сервера Presentator.
//! Каждый тест создаёт ТОЛЬКО локальный сервер 127.0.0.1:0 (случайный порт)
//! с отдельным временным каталогом. Никакого PowerPoint, реального GUI или
//! доступа к запущенному Presentator здесь нет.

use super::*;
use std::net::SocketAddr;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

type TestSocket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>;
const WAIT: Duration = Duration::from_secs(5);
const TEST_PASSWORD: &str = "local_test_only";

struct Sandbox {
    addr: SocketAddr,
    dir: PathBuf,
    events: Receiver<SrvEvent>,
    state: watch::Sender<String>,
    thumbs: watch::Sender<Thumbs>,
    // Эти sender-ы нужно держать живыми, иначе watch::Receiver::changed() завершится.
    _health: watch::Sender<String>,
    accept_task: JoinHandle<()>,
}

impl Sandbox {
    async fn new() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("локальный TCP-порт");
        let addr = listener.local_addr().expect("адрес локального сервера");
        let dir = std::env::temp_dir().join(format!(
            "presentator_test_{}_{}", std::process::id(), unique_prefix()
        ));
        std::fs::create_dir_all(&dir).expect("временный каталог для загрузок");
        let (ev_tx, events) = mpsc::channel();
        let (state, state_rx) = watch::channel(String::new());
        let (health, health_rx) = watch::channel(String::new());
        let (thumbs, thumbs_rx) = watch::channel(Thumbs::default());
        let clients = Arc::new(AtomicUsize::new(0));
        let server_dir = dir.clone();
        let accept_task = tokio::spawn(async move {
            // Создаём по одной задаче на подключение, как в обычном сервере.
            while let Ok((stream, _)) = listener.accept().await {
                let (ev, clients, dir) = (ev_tx.clone(), clients.clone(), server_dir.clone());
                let (state, health, thumbs) =
                    (state_rx.clone(), health_rx.clone(), thumbs_rx.clone());
                tokio::spawn(async move {
                    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
                    // Боевой порог тишины (30 с) не годится для небыстрых тестов —
                    // здесь молчание клиента не рвёт соединение.
                    serve_client(stream, TEST_PASSWORD.to_string(), dir, state, health, thumbs,
                        &ev, &wake, &clients, Duration::from_secs(3600)).await;
                });
            }
        });
        Self { addr, dir, events, state, thumbs, _health: health, accept_task }
    }

    async fn connect_raw(&self) -> TestSocket {
        let url = format!("ws://127.0.0.1:{}/", self.addr.port());
        let (ws, _) = timeout(WAIT, tokio_tungstenite::connect_async(url))
            .await.expect("таймаут WebSocket").expect("подключение WebSocket");
        ws
    }

    async fn connect(&self, upload: bool) -> TestSocket {
        let mut ws = self.connect_raw().await;
        ws.send(js(&C2S::Hello {
            password: TEST_PASSWORD.into(), upload, version: "test-client".into(),
        })).await.expect("Hello");
        assert!(matches!(next_reply(&mut ws).await, S2C::Welcome), "авторизация тестового клиента");
        ws
    }

    async fn event(&self) -> SrvEvent {
        for _ in 0..500 {
            match self.events.try_recv() {
                Ok(ev) => return ev,
                Err(TryRecvError::Disconnected) => panic!("канал событий неожиданно закрыт"),
                Err(TryRecvError::Empty) => sleep(Duration::from_millis(10)).await,
            }
        }
        panic!("таймаут ожидания события локального сервера")
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        self.accept_task.abort();
        // После завершения теста только наш уникальный каталог.
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn next_message(ws: &mut TestSocket) -> Message {
    timeout(WAIT, ws.next()).await.expect("таймаут ответа сервера")
        .expect("соединение завершилось раньше ответа")
        .expect("ошибка чтения WebSocket")
}

async fn next_reply(ws: &mut TestSocket) -> S2C {
    let Message::Text(text) = next_message(ws).await else {
        panic!("ожидался текстовый ответ WebSocket");
    };
    serde_json::from_str(text.as_str()).expect("корректный JSON протокола")
}

fn expect_clients(ev: SrvEvent, expected: usize) {
    match ev {
        SrvEvent::Clients(n) => assert_eq!(n, expected),
        _ => panic!("ожидалось изменение числа клиентов"),
    }
}

// ---------------------------------------------------------------- этап 3: отказы, одновременные клиенты и публикация

fn test_publisher() -> (
    ServerHandle,
    watch::Receiver<String>,
    watch::Receiver<Thumbs>,
    watch::Receiver<String>,
) {
    let (state_tx, state_rx) = watch::channel(String::new());
    let (health_tx, health_rx) = watch::channel(String::new());
    let (thumbs_tx, thumbs_rx) = watch::channel(Thumbs::default());
    let (stop_tx, _stop_rx) = oneshot::channel::<()>();
    (
        ServerHandle { state_tx, health_tx: Arc::new(health_tx), thumbs_tx, _stop: stop_tx },
        state_rx,
        thumbs_rx,
        health_rx,
    )
}

// ---------------------------------------------------------------- stage 10: real protocol/failure-recovery regression checks.
// All tests use an actual TCP WebSocket connection on a random localhost port.
// No fake server responses, presentation files or running Presentator instance.

// ---------------------------------------------------------------- stage 11: real protocol regression tests for upload quotas.
// Each test runs against the production serve_client over a real localhost socket.

mod authentication;
mod commands;
mod resilience;
mod transfer;
