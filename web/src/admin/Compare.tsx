export function AdminCompare() {
  return (
    <div>
      <h1>模型对照</h1>
      <p className="lead">多模型横评面板（简化占位）。</p>
      <div className="panel">
        <h2>对照台</h2>
        <p className="muted">
          旧版 CompareWorkbench 已移除。新版将基于 /api/compare 重建；当前仅保留入口。
        </p>
        <div className="form-row">
          <label>提示词</label>
          <textarea rows={4} disabled placeholder="暂不可用" />
        </div>
        <div className="form-actions">
          <button type="button" disabled>
            创建运行
          </button>
        </div>
      </div>
    </div>
  );
}
