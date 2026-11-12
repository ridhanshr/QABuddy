#[tauri::command]
pub async fn cancel_request(request_id: String) -> Result<(), String> {
    // Stops a running LLM generation registered under this id (FR-029); no-op otherwise.
    crate::services::llm_generation::cancel(&request_id);
    Ok(())
}
