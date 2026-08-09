<?php
namespace TypechoPlugin\XujingCompare;

if (!defined('__TYPECHO_ROOT_DIR__')) {
    exit;
}

/**
 * XujingCompare 后台面板：快照列表 + 导入。
 * 由 Typecho extending.php?panel=XujingCompare/Panel.php 加载。
 * 带 id 参数时渲染编辑视图（EditPanel）。
 */

require_once __DIR__ . '/Plugin.php';
require_once __DIR__ . '/EditPanel.php';
require_once __DIR__ . '/Votes.php';

class Panel
{
    public static function render()
    {
        $options = \Typecho\Widget::widget('Widget_Options');
        $actionUrl = \Widget\Security::alloc()->getTokenUrl(
            \Typecho\Router::url(
                'do',
                array('action' => Action::ACTION_NAME),
                \Typecho\Common::url('index.php', $options->rootUrl)
            )
        );
        $panelUrl = \Helper::url('XujingCompare/Panel.php');

        $items = self::listRuns();
        $count = count($items);
        ?>
<div class="typecho-page-title">
    <h2>模型对照</h2>
</div>

<div class="typecho-list" id="xujing-cmp-list">
    <h3>导入快照</h3>
    <p class="description">
        在 xujing Web 的「模型对照」页面点击「导出 JSON」，把下载的
        <code>compare-xxx.json</code> 内容粘贴到下方（或上传文件）后导入。
        导入后即可在文章中使用 <code>[xujing-compare id="xxx"]</code> 渲染。
        同一提示词分多次生成时，可选「增量合并到已有」把新候选追加到目标快照。
    </p>
    <form method="post" action="<?php echo htmlspecialchars($actionUrl . '&do=import'); ?>" enctype="multipart/form-data">
        <p>
            <textarea name="json" rows="8" style="width:100%; box-sizing:border-box;" placeholder='粘贴 Web 对照台导出的 JSON（{ "id": "...", "candidates": [...] }）'></textarea>
        </p>
        <p>
            <label>或上传 .json 文件：</label>
            <input type="file" name="file" accept=".json,application/json">
        </p>
        <p>
            <label style="display:block; margin-bottom:0.35rem;">导入模式</label>
            <label style="margin-right:1rem;">
                <input type="radio" name="merge_mode" value="new" checked> 新建 / 覆盖同 id
            </label>
            <label>
                <input type="radio" name="merge_mode" value="merge" <?php echo empty($items) ? 'disabled' : ''; ?>> 增量合并到已有
            </label>
        </p>
        <p>
            <label for="xujing-merge-into">合并目标快照</label>
            <select name="merge_into" id="xujing-merge-into" style="min-width:280px; max-width:100%;" <?php echo empty($items) ? 'disabled' : ''; ?>>
                <option value="">— 选择已有快照 —</option>
                <?php foreach ($items as $it): ?>
                <option value="<?php echo htmlspecialchars($it['id']); ?>">
                    <?php echo htmlspecialchars($it['id']); ?>
                    · <?php echo htmlspecialchars($it['prompt'] !== '' ? $it['prompt'] : '（无提示词）'); ?>
                    · <?php echo (int)$it['cands']; ?> 候选
                </option>
                <?php endforeach; ?>
            </select>
            <span class="description" style="display:block; margin-top:4px;">
                合并时以目标快照的 system/prompt/verdict 为准，仅追加候选；不覆盖目标原文。
            </span>
        </p>
        <p>
            <button type="submit" class="btn btn-primary">导入</button>
        </p>
    </form>
</div>

<div class="typecho-list">
    <div class="typecho-list-operate">
        <strong>快照（<?php echo $count; ?>）</strong>
    </div>
    <div class="typecho-table-wrap">
        <table class="typecho-list-table">
            <colgroup>
                <col width="4%">
                <col width="16%">
                <col width="22%">
                <col width="12%">
                <col width="12%">
                <col width="8%">
                <col width="12%">
                <col width="14%">
            </colgroup>
            <thead>
                <tr>
                    <th>#</th>
                    <th>快照 id</th>
                    <th>提示词</th>
                    <th>候选</th>
                    <th>读者均分</th>
                    <th>模式</th>
                    <th>生成时间</th>
                    <th>操作</th>
                </tr>
            </thead>
            <tbody>
            <?php if (empty($items)): ?>
                <tr>
                    <td colspan="8">暂无快照。先导入一份对照 JSON。</td>
                </tr>
            <?php else: ?>
                <?php $i = 0; foreach ($items as $it): $i++; ?>
                <tr>
                    <td><?php echo $i; ?></td>
                    <td>
                        <code style="font-size:12px; word-break:break-all;"><?php echo htmlspecialchars($it['id']); ?></code>
                        <div class="description" style="margin-top:4px;">
                            正文短代码：[xujing-compare id=…]
                        </div>
                    </td>
                    <td title="<?php echo htmlspecialchars($it['prompt']); ?>">
                        <?php echo htmlspecialchars($it['prompt']); ?>
                        <div class="description" style="margin-top:4px;">
                            审计 <?php echo htmlspecialchars($it['auditor']); ?>
                            <?php if ($it['best'] !== ''): ?> · 最佳 <?php echo htmlspecialchars($it['best']); ?><?php endif; ?>
                        </div>
                    </td>
                    <td>
                        <?php echo $it['cands']; ?> 个
                        <div class="description" style="margin-top:4px;">
                            <?php echo htmlspecialchars($it['generators']); ?>
                        </div>
                    </td>
                    <td><?php echo htmlspecialchars($it['vote_summary']); ?></td>
                    <td><?php echo htmlspecialchars($it['mode']); ?></td>
                    <td><?php echo htmlspecialchars($it['created_fmt']); ?></td>
                    <td>
                        <a class="btn btn-sm" href="<?php echo htmlspecialchars($panelUrl . '&id=' . urlencode($it['id'])); ?>">编辑</a>
                        <a class="btn btn-sm" href="<?php echo htmlspecialchars($actionUrl . '&do=export&id=' . urlencode($it['id'])); ?>">导出</a>
                        <?php if ($it['has_original']): ?>
                        <a class="btn btn-sm" href="<?php echo htmlspecialchars($actionUrl . '&do=restore&id=' . urlencode($it['id'])); ?>" onclick="return confirm('还原为导入时的原始数据？当前编辑将丢失。');">还原</a>
                        <?php endif; ?>
                        <a class="btn btn-sm" href="<?php echo htmlspecialchars($actionUrl . '&do=clear_votes&id=' . urlencode($it['id'])); ?>" onclick="return confirm('清空该快照的全部读者投票？');">清投票</a>
                        <a class="btn btn-sm btn-danger" href="<?php echo htmlspecialchars($actionUrl . '&do=delete&id=' . urlencode($it['id'])); ?>" onclick="return confirm('删除该快照？（可到 data/.trash 找回）');">删除</a>
                    </td>
                </tr>
                <?php endforeach; ?>
            <?php endif; ?>
            </tbody>
        </table>
    </div>
</div>
        <?php
    }

    /**
     * 列出快照（按 created_at 新→旧）。
     */
    protected static function listRuns()
    {
        $dir = Plugin::dataDir();
        $items = array();
        if (!is_dir($dir)) {
            return $items;
        }
        foreach (glob($dir . '/*.json') as $f) {
            $base = basename($f, '.json');
            // 跳过原始备份 {id}.original.json（导入时自动生成，非独立快照）
            if ($base === '' || $base === '.trash' || substr($base, -9) === '.original') {
                continue;
            }
            $raw = @file_get_contents($f);
            $d = $raw ? json_decode($raw, true) : null;
            if (!is_array($d)) {
                continue;
            }
            $created = isset($d['created_at']) ? (string)$d['created_at'] : '0';
            $modelLabels = self::candidateModels($d);
            $items[] = array(
                'id' => $base,
                'prompt' => isset($d['prompt']) ? Plugin::truncateText($d['prompt'], 60) : '',
                'auditor' => isset($d['auditor']) ? $d['auditor'] : '',
                'mode' => isset($d['mode']) && $d['mode'] !== '' ? $d['mode'] : '—',
                'generators' => $modelLabels !== ''
                    ? $modelLabels
                    : (isset($d['generators']) && is_array($d['generators'])
                        ? implode('、', $d['generators'])
                        : '—'),
                'cands' => isset($d['candidates']) && is_array($d['candidates'])
                    ? count($d['candidates'])
                    : 0,
                'best' => self::bestLabel($d),
                'vote_summary' => Votes::listSummaryText($base),
                'created_fmt' => $created !== '0'
                    ? date('Y-m-d H:i', (int)((int)$created / 1000))
                    : '—',
                'has_original' => is_file(Plugin::runPath($base . '.original')),
            );
        }
        usort($items, function ($a, $b) {
            $ta = strtotime($a['created_fmt']);
            $tb = strtotime($b['created_fmt']);
            if ($ta === $tb) {
                return 0;
            }
            return ($ta === false || $ta < $tb) ? 1 : -1;
        });
        return $items;
    }

    protected static function bestLabel($d)
    {
        if (!isset($d['best_index']) || !is_array($d['candidates'])) {
            return '';
        }
        foreach ($d['candidates'] as $c) {
            if (isset($c['index']) && (int)$c['index'] === (int)$d['best_index']) {
                return Plugin::candidateLabel($c);
            }
        }
        return '';
    }

    /** 列表用：候选真实 model 名并集 */
    protected static function candidateModels($d)
    {
        if (empty($d['candidates']) || !is_array($d['candidates'])) {
            return '';
        }
        $names = array();
        foreach ($d['candidates'] as $c) {
            $label = Plugin::candidateLabel($c);
            if ($label !== '' && !in_array($label, $names, true)) {
                $names[] = $label;
            }
        }
        return $names ? implode('、', $names) : '';
    }
}

// 入口：带 id 参数时渲染编辑视图，否则渲染列表 + 导入。
$__editId = isset($_GET['id']) ? preg_replace('/[^0-9a-zA-Z_-]/', '', $_GET['id']) : '';
if ($__editId !== '' && is_file(Plugin::runPath($__editId))) {
    EditPanel::render($__editId);
} else {
    Panel::render();
}
