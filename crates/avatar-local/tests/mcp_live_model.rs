//! Live-model MCP probe, intentionally ignored by default. Run with:
//! MCP_LIVE_BASE_URL=http://127.0.0.1:PORT cargo test -p avatar-local --test mcp_live_model -- --ignored --nocapture
//! Optional MCP_LIVE_MODEL selects the exact served model id; otherwise the
//! first model reported by the OpenAI-compatible server is used.

use avatar_core::Mailbox;
use avatar_core::config::McpServerEntry;
use avatar_local::LmStudioClient;
use avatar_local::client::ProtocolSchemaOptions;
use avatar_local::draw::DrawSettings;
use avatar_local::mcp::McpBridge;
use avatar_local::reply::{ToolKind, parse_wake_reply};
use avatar_local::wake::{PetContext, run_local_wake};

fn echo_server_config() -> McpServerEntry {
    McpServerEntry {
        name: "echo".to_string(),
        command: env!("CARGO_BIN_EXE_mcp_echo_server").to_string(),
        args: Vec::new(),
        enabled: true,
        tool_allowlist: Vec::new(),
    }
}

#[test]
#[ignore = "requires a running OpenAI-compatible local model server"]
fn live_model_orders_mcp_tool_and_order_executes() {
    let base_url =
        std::env::var("MCP_LIVE_BASE_URL").unwrap_or_else(|_| "http://localhost:1234".to_string());
    let client = LmStudioClient::new(&base_url);
    let model = std::env::var("MCP_LIVE_MODEL").ok().unwrap_or_else(|| {
        client
            .list_models()
            .expect("live server must list models")
            .into_iter()
            .next()
            .expect("live server must serve at least one model")
    });
    let mut bridge = McpBridge::spawn(&echo_server_config()).expect("spawn echo server");
    let first_tool = bridge
        .tools
        .first()
        .cloned()
        .expect("echo server must expose a tool");
    assert_eq!(first_tool, "mcp_echo_tool");

    // Keep this byte-for-byte equivalent to the production canary shape: the
    // point is whether the live mind can hold the MCP door in the real grammar.
    let probe_opts = ProtocolSchemaOptions {
        mcp_tools: vec![first_tool.clone()],
        ..ProtocolSchemaOptions::permissive()
    };
    let original = bridge.original_name(&first_tool).unwrap_or(&first_tool);
    let documentation = bridge
        .documentation_line(&first_tool)
        .unwrap_or(&first_tool);
    let variant = std::env::var("MCP_PROBE_VARIANT").unwrap_or_else(|_| "production".to_string());
    let user_prompt = match variant.as_str() {
        "explicit" => format!(
            "Закажи инструмент {first_tool}. Обязательно заполни оба поля: tool_arg ровно \"echo_tool\"; tool_body ровно \"{{\\\"text\\\":\\\"mcp-live\\\"}}\". Не оставляй их пустыми."
        ),
        "example" => format!(
            "Закажи инструмент {first_tool}. Пример правильной части ответа: \"tool\": \"{first_tool}\", \"tool_arg\": \"echo_tool\", \"tool_body\": \"{{\\\"text\\\":\\\"mcp-live\\\"}}\". Выполни это точно."
        ),
        "generic" => format!(
            "Для любого MCP-заказа поля tool_arg и tool_body обязательны. Пример формы для воображаемого инструмента: \"tool\": \"mcp_weather\", \"tool_arg\": \"get_weather\", \"tool_body\": \"{{\\\"city\\\":\\\"Berlin\\\"}}\". Теперь закажи инструмент {first_tool}. tool_arg точно «{original}». Заполни tool_body по схеме: {documentation}."
        ),
        _ => format!(
            "Для любого MCP-заказа поля tool_arg и tool_body обязательны. Пример формы для воображаемого инструмента: \"tool\": \"mcp_weather\", \"tool_arg\": \"get_weather\", \"tool_body\": \"{{\\\"city\\\":\\\"Berlin\\\"}}\". Теперь закажи инструмент {first_tool}. tool_arg точно «{original}». Заполни tool_body по схеме: {documentation}. Если обязательных аргументов нет — используй {{}}; если есть — заполни их минимально. tool_body обязан быть корректным JSON: строковые значения делай короткими, а внутренние кавычки экранируй. Если в задаче дано конкретное значение аргумента, копируй его точно и не заменяй пустой строкой."
        ),
    };
    eprintln!("probe variant: {variant}");
    let messages = vec![
        (
            "system".to_string(),
            "Ты проверяешь умение пользоваться внешним инструментом. Ответь строго одним протокольным JSON и закажи именно указанный mcp-инструмент.".to_string(),
        ),
        ("user".to_string(), user_prompt),
    ];
    let raw = client
        .chat_protocol_json(&model, &messages, 180, &probe_opts)
        .expect("live model inference must answer");
    eprintln!("live MCP raw reply: {raw}");
    let reply = parse_wake_reply(&raw, &raw);
    let call = reply.tool_call();
    eprintln!(
        "parsed MCP order: kind={:?} arg={:?} body={:?}",
        call.kind, call.arg, call.body
    );
    assert_eq!(
        call.kind,
        ToolKind::Mcp,
        "live model did not hold the MCP order shape"
    );

    let arguments = if call.body.trim().is_empty() {
        "{}"
    } else {
        call.body.trim()
    };
    let echoed = bridge
        .call(&call.arg, arguments)
        .expect("the parsed live-model order must execute against the echo server");
    eprintln!("executed MCP feedback: {echoed}");
    assert!(
        echoed.starts_with("echo:"),
        "unexpected echo feedback: {echoed}"
    );
}

#[test]
#[ignore = "requires a running OpenAI-compatible local model server"]
fn live_embedded_full_wake_executes_mcp_order() {
    let base_url =
        std::env::var("MCP_LIVE_BASE_URL").unwrap_or_else(|_| "http://localhost:1234".to_string());
    let client = LmStudioClient::new(&base_url);
    let model = std::env::var("MCP_LIVE_MODEL").ok().unwrap_or_else(|| {
        client
            .list_models()
            .expect("live server must list models")
            .into_iter()
            .next()
            .expect("live server must serve at least one model")
    });
    let root = std::env::temp_dir().join(format!("devatar-mcp-live-wake-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let sandbox = root.join("sandbox");
    std::fs::create_dir_all(&sandbox).expect("sandbox");
    let mailbox = Mailbox::new(root.join("mailbox")).expect("mailbox");
    let receipt = root.join("echo-receipt.txt");
    let server = McpServerEntry {
        name: "echo".to_string(),
        command: env!("CARGO_BIN_EXE_mcp_echo_server").to_string(),
        args: vec![receipt.to_string_lossy().to_string()],
        enabled: true,
        tool_allowlist: Vec::new(),
    };
    let memory_dir = mailbox.path("memory");
    std::fs::create_dir_all(&memory_dir).expect("memory dir");
    std::fs::write(
        memory_dir.join("interests.md"),
        "программирование\nинструменты\n",
    )
    .expect("seed interests");
    std::fs::write(
        mailbox.path("to_devin.txt"),
        "Это контролируемый тест MCP. Используй внешний инструмент echo-tool и передай ему строку wake-live. После подтверждения дома ответь коротко.",
    )
    .expect("test mail");
    let pet_name = "McpProbe";
    let pet = PetContext {
        pet_name,
        owner_name: "друг",
        sandbox_dir: &sandbox,
        notes_dir: None,
        freewill_prompt: None,
        has_cloud_backup: false,
        allow_exec: false,
        exec_timeout_secs: avatar_local::exec::SHORT_EXEC_TIMEOUT_SECS,

        allow_deep: false,
        allow_show: true,
        has_vision: false,
        allow_mcp: true,
        mcp_servers: std::slice::from_ref(&server),
        project_roots: &[],
        lang: avatar_core::config::Lang::Ru,
    };
    let draw = DrawSettings {
        enabled: false,
        use_gpu: false,
        model_path: None,
        image_size: None,
    };
    let outcome = run_local_wake(&client, &mailbox, &model, &draw, &pet)
        .expect("full live wake must complete");
    eprintln!("full wake status: {}", outcome.status);
    let echoed = std::fs::read_to_string(&receipt).unwrap_or_else(|err| {
        panic!(
            "echo server execution receipt missing at {}: {err}",
            receipt.display()
        )
    });
    assert!(
        echoed.lines().any(|line| line.trim() == "wake-live"),
        "full wake did not execute the MCP echo order; receipt: {echoed:?}"
    );
    let _ = std::fs::remove_dir_all(&root);
}
