use avatar_core::config::McpServerEntry;
use avatar_local::mcp::McpBridge;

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
fn mcp_stdio_end_to_end_initialize_list_and_call() {
    let mut bridge = McpBridge::spawn(&echo_server_config()).expect("spawn echo server");
    assert!(
        bridge.tools.contains(&"mcp_echo_echo_tool".to_string()),
        "hyphenated server tool must flatten into grammar: {:?}",
        bridge.tools
    );
    let documentation = bridge.tool_documentation();
    assert!(
        documentation.contains("echo-tool") && documentation.contains("\"text\""),
        "prompt documentation must carry original name and input schema: {documentation}"
    );

    // Exact original spelling is what the creature is instructed to put in
    // tool_arg; discovery must preserve the hyphen rather than reconstruct it.
    let original = bridge
        .call("echo-tool", r#"{"text":"privet"}"#)
        .expect("call by original tool name");
    assert_eq!(original, "echo:privet");

    // The flattened grammar spelling resolves through the same explicit map.
    let flat = bridge
        .call("mcp_echo_echo_tool", r#"{"text":"mir"}"#)
        .expect("call by flattened grammar name");
    assert_eq!(flat, "echo:mir");
}

#[test]
fn mcp_bad_arguments_and_unknown_tools_fail_honestly() {
    let mut bridge = McpBridge::spawn(&echo_server_config()).expect("spawn echo server");
    let unknown = bridge.call("missing", "{}").expect_err("unknown must fail");
    assert!(unknown.contains("unknown or undiscovered"), "{unknown}");
    let scalar = bridge
        .call("echo-tool", "42")
        .expect_err("scalar arguments must fail");
    assert!(scalar.contains("JSON object"), "{scalar}");
    let malformed = bridge
        .call("echo-tool", "{")
        .expect_err("malformed arguments must fail");
    assert!(malformed.contains("JSON"), "{malformed}");
    let schema_invalid = bridge
        .call("echo-tool", r#"{"text":""}"#)
        .expect_err("schema-invalid arguments must fail before side effects");
    assert!(schema_invalid.contains("inputSchema"), "{schema_invalid}");
}
