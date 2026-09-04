export function AdminExtract() {
  return (
    <div>
      <h1>技法提取</h1>
      <p className="lead">从小说文本提取全局技法（占位）。</p>
      <div className="panel">
        <h2>说明</h2>
        <p className="muted">
          TypeScript 服务端暂未暴露完整提取流水线。后续将对接 /api/global-crafts/extract。
          当前可在「全局技法」页手动维护条目。
        </p>
        <div className="form-row">
          <label>小说文件路径</label>
          <input disabled placeholder="暂不可用" />
        </div>
        <div className="form-actions">
          <button type="button" disabled>
            开始提取
          </button>
        </div>
      </div>
    </div>
  );
}
