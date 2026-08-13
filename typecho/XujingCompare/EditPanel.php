<?php
namespace TypechoPlugin\XujingCompare;

if (!defined('__TYPECHO_ROOT_DIR__')) {
    exit;
}

/**
 * XujingCompare 后台编辑面板：修改 prompt / verdict / 候选文本与分数 / 排名。
 * 由 Panel.php 在带 id 参数时调用。
 */

require_once __DIR__ . '/Plugin.php';
require_once __DIR__ . '/Action.php';

class EditPanel
{
    public static function render($id)
    {
        $path = Plugin::runPath($id);
        $raw = @file_get_contents($path);
        $d = $raw ? json_decode($raw, true) : null;
        if (!is_array($d)) {
            echo '<div class="typecho-page-title"><h2>模型对照 · 编辑</h2></div><p class="message error">快照解析失败。</p>';
            return;
        }

        $options = \Typecho\Widget::widget('Widget_Options');
        $actionUrl = \Widget\Security::alloc()->getTokenUrl(
            \Typecho\Router::url(
                'do',
                array('action' => Action::ACTION_NAME),
                \Typecho\Common::url('index.php', $options->rootUrl)
            ) . '?do=save&id=' . urlencode($id)
        );
        $deleteCandUrl = \Widget\Security::alloc()->getTokenUrl(
            \Typecho\Router::url(
                'do',
                array('action' => Action::ACTION_NAME),
                \Typecho\Common::url('index.php', $options->rootUrl)
            ) . '?do=delete_candidate&id=' . urlencode($id)
        );
        $panelUrl = \Helper::url('XujingCompare/Panel.php');
        $hasOriginal = is_file(Plugin::runPath($id . '.original'));

        $candidates = isset($d['candidates']) && is_array($d['candidates']) ? $d['candidates'] : array();
        $rankOf = self::rankMap($d);
        $modeOptions = self::modeOptions();

        $field = function ($v, $key = null) {
            if ($key !== null && !isset($v[$key])) {
                return '';
            }
            $val = $key !== null ? $v[$key] : $v;
            return htmlspecialchars(is_scalar($val) ? (string)$val : '');
        };
        ?>
<div class="typecho-page-title">
    <h2>模型对照 · 编辑 <?php echo htmlspecialchars($id); ?></h2>
    <p class="description">
        修改后保存将覆盖前台展示。原始导入数据已备份，可在列表中「还原」。
        <a href="<?php echo htmlspecialchars($panelUrl); ?>">返回列表</a>
    </p>
</div>

<form method="post" action="<?php echo htmlspecialchars($actionUrl); ?>">
    <div class="typecho-list" style="margin-bottom:1rem;">
        <div class="typecho-page-title">
            <h3>概览</h3>
        </div>
        <div class="typecho-table-wrap">
            <table class="typecho-list-table" style="width:100%;">
                <tbody>
                    <tr>
                        <th style="width:120px;">提示词</th>
                        <td><textarea name="prompt" rows="3" style="width:100%; box-sizing:border-box;"><?php echo $field($d, 'prompt'); ?></textarea></td>
                    </tr>
                    <tr>
                        <th>总评 verdict</th>
                        <td><textarea name="verdict" rows="2" style="width:100%; box-sizing:border-box;"><?php echo $field($d, 'verdict'); ?></textarea></td>
                    </tr>
                    <tr>
                        <th>审计模型</th>
                        <td><input type="text" name="auditor" value="<?php echo $field($d, 'auditor'); ?>" style="width:60%;"></td>
                    </tr>
                    <tr>
                        <th>模式 mode</th>
                        <td>
                            <select name="mode" style="width:auto;">
                                <?php foreach ($modeOptions as $val): ?>
                                <option value="<?php echo htmlspecialchars($val); ?>" <?php if (isset($d['mode']) && $d['mode'] === $val): ?>selected<?php endif; ?>>
                                    <?php echo $val === '' ? '（自定义）' : htmlspecialchars($val); ?>
                                </option>
                                <?php endforeach; ?>
                            </select>
                        </td>
                    </tr>
                    <tr>
                        <th>章号</th>
                        <td>
                            <input type="number" name="chapter_no" min="0" step="1"
                                   value="<?php echo isset($d['chapter_no']) ? (int)$d['chapter_no'] : ''; ?>">
                            <span class="description">0 或留空表示不关联章节</span>
                        </td>
                    </tr>
                </tbody>
            </table>
        </div>
    </div>

    <?php foreach ($candidates as $k => $c): $idx = isset($c['index']) ? (int)$c['index'] : $k; ?>
    <div class="typecho-list" style="margin-bottom:1rem;">
        <div class="typecho-page-title">
            <h3>
                候选 <?php echo $k + 1; ?>
                <span class="description">
                    <?php echo $field($c, 'profile'); ?>
                    <?php if (!empty($c['model'])): ?> · <?php echo $field($c, 'model'); ?><?php endif; ?>
                </span>
                <?php if (count($candidates) > 1): ?>
                <a class="btn btn-sm btn-danger" style="float:right;"
                   href="<?php echo htmlspecialchars($deleteCandUrl . '&cand=' . $idx); ?>"
                   onclick="return confirm('删除该候选？将立即从快照中移除并清理其读者投票。');">删除候选</a>
                <?php endif; ?>
            </h3>
        </div>
        <div class="typecho-table-wrap">
            <table class="typecho-list-table" style="width:100%;">
                <tbody>
                    <tr>
                        <th style="width:120px;">名次</th>
                        <td>
                            <input type="hidden" name="rank_index[]" value="<?php echo $idx; ?>">
                            <input type="hidden" name="cand_index[]" value="<?php echo $idx; ?>">
                            <input type="number" name="rank_no[]" min="1" step="1" style="width:80px;"
                                   value="<?php echo isset($rankOf[$idx]) ? $rankOf[$idx] : ''; ?>">
                            <span class="description">第几名（1 为最佳）；不填则按原快照排名兜底</span>
                        </td>
                    </tr>
                    <tr>
                        <th>overall 总分</th>
                        <td><input type="number" name="cand_overall_<?php echo $idx; ?>" step="0.1"
                                   value="<?php echo isset($c['score']['overall']) ? htmlspecialchars((string)$c['score']['overall']) : ''; ?>"></td>
                    </tr>
                    <tr>
                        <th>维度分</th>
                        <td>
                            <textarea name="cand_scores_<?php echo $idx; ?>" rows="4" style="width:100%; box-sizing:border-box;"
                                placeholder="每行一个，格式：维度名=分数&#10;语言质感=8&#10;叙事节奏=7"><?php echo self::scoresText($c); ?></textarea>
                        </td>
                    </tr>
                    <tr>
                        <th>评语</th>
                        <td><textarea name="cand_comment_<?php echo $idx; ?>" rows="2" style="width:100%; box-sizing:border-box;"><?php echo self::scoreComment($c); ?></textarea></td>
                    </tr>
                    <tr>
                        <th>优点</th>
                        <td><textarea name="cand_strengths_<?php echo $idx; ?>" rows="2" style="width:100%; box-sizing:border-box;" placeholder="每行一条"><?php echo self::linesText(isset($c['score']['strengths']) ? $c['score']['strengths'] : null); ?></textarea></td>
                    </tr>
                    <tr>
                        <th>不足</th>
                        <td><textarea name="cand_weaknesses_<?php echo $idx; ?>" rows="2" style="width:100%; box-sizing:border-box;" placeholder="每行一条"><?php echo self::linesText(isset($c['score']['weaknesses']) ? $c['score']['weaknesses'] : null); ?></textarea></td>
                    </tr>
                    <tr>
                        <th>正文</th>
                        <td><textarea name="cand_text_<?php echo $idx; ?>" rows="12" style="width:100%; box-sizing:border-box; font-family:monospace;"><?php echo $field($c, 'text'); ?></textarea></td>
                    </tr>
                </tbody>
            </table>
        </div>
    </div>
    <?php endforeach; ?>

    <div>
        <button type="submit" class="btn btn-primary">保存</button>
        <a class="btn" href="<?php echo htmlspecialchars($panelUrl); ?>">取消</a>
        <?php if ($hasOriginal): ?>
        <a class="btn btn-danger" href="<?php echo htmlspecialchars(\Widget\Security::alloc()->getTokenUrl(\Typecho\Router::url('do', array('action' => Action::ACTION_NAME), \Typecho\Common::url('index.php', $options->rootUrl)) . '?do=restore&id=' . urlencode($id))); ?>"
           onclick="return confirm('还原为导入时的原始数据？当前编辑将丢失。');">还原原始数据</a>
        <?php endif; ?>
    </div>
</form>
        <?php
    }

    /**
     * index → 名次（1 起）；不在 ranking 中返回空。
     */
    protected static function rankMap($d)
    {
        $out = array();
        if (!isset($d['ranking']) || !is_array($d['ranking'])) {
            return $out;
        }
        $n = 1;
        foreach ($d['ranking'] as $idx) {
            $out[(int)$idx] = $n;
            $n++;
        }
        return $out;
    }

    protected static function scoresText($c)
    {
        if (!is_array($c)
            || !isset($c['score'])
            || !is_array($c['score'])
            || !isset($c['score']['scores'])
            || !is_array($c['score']['scores'])) {
            return '';
        }
        $lines = array();
        foreach ($c['score']['scores'] as $k => $v) {
            $lines[] = $k . '=' . $v;
        }
        return htmlspecialchars(implode("\n", $lines));
    }

    protected static function scoreComment($c)
    {
        if (is_array($c) && isset($c['score']) && is_array($c['score']) && isset($c['score']['comment'])) {
            return htmlspecialchars((string)$c['score']['comment']);
        }
        return '';
    }

    protected static function linesText($lines)
    {
        if (!is_array($lines)) {
            return '';
        }
        return htmlspecialchars(implode("\n", $lines));
    }

    protected static function modeOptions()
    {
        return array(
            '', 'body', 'polish', 'drive', 'outline', 'worldbuild',
            'character', 'shuangdian', 'maintain', 'editor', 'narrative', 'free',
        );
    }
}
