use crate::error::IpcError;
use crate::storage::queries::{DailyTraffic, HistoryQuery};
use crate::storage::writer::{HistoryChange, HistorySink, WriterHandle};
use std::path::PathBuf;
use tauri::ipc::Channel;
use tauri::State;

#[tauri::command]
#[specta::specta]
pub async fn query_traffic_history(
    writer: State<'_, WriterHandle>,
    query: HistoryQuery,
    on_change: Channel<HistoryChange>,
) -> Result<Vec<DailyTraffic>, IpcError> {
    let sink = HistorySink {
        id: on_change.id(),
        send: Box::new(move |change| on_change.send(change).is_ok()),
    };
    Ok(writer.read_history(query, Some(sink)).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn unwatch_traffic_history(
    writer: State<'_, WriterHandle>,
    id: u32,
) -> Result<(), IpcError> {
    Ok(writer.unwatch_history(id).await?)
}

#[derive(serde::Deserialize, specta::Type)]
pub struct ExportArgs {
    pub query: HistoryQuery,
    pub path: String,
}

#[derive(serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub saved_to: String,
    pub rows: usize,
}

#[tauri::command]
#[specta::specta]
pub async fn export_traffic_csv(
    writer: State<'_, WriterHandle>,
    args: ExportArgs,
) -> Result<ExportResult, IpcError> {
    let rows = writer.query_history(args.query).await?;
    let path = PathBuf::from(&args.path);
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(crate::error::AppError::Io)?;
    }
    let mut out = String::new();
    // UTF-8 BOM so Excel reads it correctly.
    out.push('\u{FEFF}');
    out.push_str("date,iface_luid,bytes_recv,bytes_sent\n");
    for r in &rows {
        let iface = r.iface.as_deref().unwrap_or("");
        out.push_str(&format!(
            "{},{},{},{}\n",
            r.date, iface, r.bytes_recv, r.bytes_sent
        ));
    }
    tokio::fs::write(&path, out)
        .await
        .map_err(crate::error::AppError::Io)?;
    Ok(ExportResult {
        saved_to: path.to_string_lossy().to_string(),
        rows: rows.len(),
    })
}
