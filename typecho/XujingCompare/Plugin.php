<?php
namespace TypechoPlugin\XujingCompare;

use Typecho\Plugin\PluginInterface;

if (!defined('__TYPECHO_ROOT_DIR__')) {
    exit;
}

/**
 * XujingCompare
 *
 * 虚静（xujing）模型对照结果展示插件。
 * 在后台导入 Web 对照台导出的快照 JSON（CompareRunSnapshot），
 * 用短代码 [xujing-compare id="..."] 在文章中静态渲染
 * 「同提示词多模型对照」展示：总评 / 排序 / 评分 / 正文并排。
 *
 * 后台可编辑快照内容（prompt / verdict / 候选文本与分数 / 排名），
 * 前台可通过短代码参数做文章级展示调整。
 *
 * @package XujingCompare
 * @version 1.0.0
 */
class Plugin implements PluginInterface
{
    /** @var bool 当前请求是否已注入前台 CSS */
    protected static $cssInjected = false;

    /** @var bool 当前请求是否已注入前台 JS（见 jsBlock） */
    protected static $jsInjectedFlag = false;

    /** @var string 模式 id → 中文标签 */
    protected static $modeLabels = array(
        'body'        => '正文 Body',
        'polish'      => '润色 Polish',
        'drive'       => 'Drive 闭环',
        'outline'     => '大纲 Outline',
        'worldbuild'  => '世界建设',
        'character'   => '人物 Character',
        'shuangdian'  => '爽点',
        'maintain'    => '维护 Maintain',
        'editor'      => '审定 Editor',
        'narrative'   => '叙事主线程',
        'free'        => '自由提示词',
    );

    /**
     * 激活插件：注册内容过滤器、后台菜单面板与 Action，创建 data 目录。
     */
    public static function activate()
    {
        \Typecho\Plugin::factory('\Widget\Base\Contents')->contentEx = array(__CLASS__, 'render');

        $dir = __DIR__ . '/data';
        if (!is_dir($dir)) {
            @mkdir($dir, 0775, true);
        }
        @chmod($dir, 0775);
        @mkdir($dir . '/.trash', 0775, true);
        @mkdir($dir . '/votes', 0775, true);
        @chmod($dir . '/votes', 0775);
        // 放宽失败时再试 0777（部分共享主机 PHP 用户与 FTP 用户不同）
        if (!is_writable($dir . '/votes')) {
            @chmod($dir, 0777);
            @chmod($dir . '/votes', 0777);
        }
        if (!is_file($dir . '/votes/index.html')) {
            @file_put_contents($dir . '/votes/index.html', '');
        }
        if (!is_file($dir . '/.htaccess')) {
            @file_put_contents(
                $dir . '/.htaccess',
                "Deny from all\n<IfModule mod_authz_core.c>\nRequire all denied\n</IfModule>\n"
            );
        }

        try {
            $menuIndex = \Helper::addMenu('XujingCompare');
            \Helper::addPanel(
                $menuIndex,
                'XujingCompare/Panel.php',
                '模型对照',
                '管理对照快照',
                'administrator'
            );
            \Helper::addAction('xujing-compare-action', 'TypechoPlugin\\XujingCompare\\Action');
        } catch (\Exception $e) {
            // 面板/动作注册失败不阻断插件启用
        }

        return 'XujingCompare 已启用。将 Web 对照台导出的 JSON 在「模型对照」面板导入后，即可用 [xujing-compare id="..."] 渲染。';
    }

    /**
     * 停用插件：移除后台菜单/面板/动作（内容过滤器由 Typecho 自动清理）。
     */
    public static function deactivate()
    {
        try {
            \Helper::removeAction('xujing-compare-action');
            $index = \Helper::removeMenu('XujingCompare');
            \Helper::removePanel($index, 'XujingCompare/Panel.php');
        } catch (\Exception $e) {
            // 清理失败不影响禁用
        }
    }

    /**
     * 全局配置：默认主题 / 显隐 / 最大并排列数。
     */
    public static function config(\Typecho\Widget\Helper\Form $form)
    {
        $theme = new \Typecho\Widget\Helper\Form\Element\Select(
            'theme',
            array('light' => '浅色', 'dark' => '深色'),
            'dark',
            '默认主题',
            '前台对照展示的主题。文章可用 theme="dark|light" 覆盖；读者也可在卡片工具栏切换。'
        );
        $form->addInput($theme);

        $showVerdict = new \Typecho\Widget\Helper\Form\Element\Radio(
            'show_verdict',
            array(1 => '显示', 0 => '隐藏'),
            1,
            '默认显示总评',
            '前台默认展示审计总评。文章可用 hide_verdict="1" 覆盖。'
        );
        $form->addInput($showVerdict);

        $showScores = new \Typecho\Widget\Helper\Form\Element\Radio(
            'show_scores',
            array(1 => '显示', 0 => '隐藏'),
            1,
            '默认显示评分',
            '前台默认展示各候选 overall 与维度分。文章可用 hide_scores="1" 覆盖。'
        );
        $form->addInput($showScores);

        $showComment = new \Typecho\Widget\Helper\Form\Element\Radio(
            'show_comment',
            array(1 => '显示', 0 => '隐藏'),
            1,
            '默认显示评语',
            '前台默认展示各候选评语 comment。文章可用 hide_comment="1" 覆盖。'
        );
        $form->addInput($showComment);

        $showBest = new \Typecho\Widget\Helper\Form\Element\Radio(
            'show_best',
            array(0 => '关闭', 1 => '开启'),
            0,
            '默认高亮「最佳」',
            '默认不按 AI 排名高亮。文章可用 show_best="1" 开启。'
        );
        $form->addInput($showBest);

        $maxCols = new \Typecho\Widget\Helper\Form\Element\Select(
            'max_cols',
            array('1' => '1（竖排）', '2' => '2'),
            '1',
            '默认并排列数',
            '默认单列竖排更紧凑。文章可用 cols="1|2" 覆盖。'
        );
        $form->addInput($maxCols);

        $enableVote = new \Typecho\Widget\Helper\Form\Element\Radio(
            'enable_vote',
            array(1 => '开启', 0 => '关闭'),
            1,
            '读者投票',
            '前台允许访客对候选打 0.0–10.0 总分，主显示平均分。文章可用 vote="0" 关闭。'
        );
        $form->addInput($enableVote);

        $voteSalt = new \Typecho\Widget\Helper\Form\Element\Text(
            'vote_salt',
            null,
            '',
            '投票指纹盐（可选）',
            '用于 Cookie/IP 指纹哈希。留空用内置默认；站点部署后勿频繁更改以免已有访客被当作新人。'
        );
        $form->addInput($voteSalt);
    }

    public static function personalConfig(\Typecho\Widget\Helper\Form $form)
    {
    }

    /**
     * contentEx 过滤器：解析 [xujing-compare ...] 短代码。
     */
    public static function render($content, $widget, $last)
    {
        if (strpos($content, '[xujing-compare') === false) {
            return $content;
        }

        return preg_replace_callback(
            '/\[xujing-compare\s+([^\]]*)\]/',
            array(__CLASS__, 'renderCallback'),
            $content
        );
    }

    /**
     * preg_replace_callback 回调：按 attrs 渲染单个对照块。
     */
    public static function renderCallback($m)
    {
        return self::renderRun($m[1]);
    }

    /**
     * 解析短代码属性串为关联数组。
     */
    protected static function parseAttrs($str)
    {
        $attrs = array();
        if (preg_match_all('/([a-zA-Z_][a-zA-Z0-9_]*)\s*=\s*"([^"]*)"/', $str, $mm, PREG_SET_ORDER)) {
            foreach ($mm as $m) {
                $attrs[strtolower($m[1])] = trim($m[2]);
            }
        }
        return $attrs;
    }

    /**
     * 读取插件全局配置（未配置返回默认值）。
     */
    protected static function pluginConfig()
    {
        $cfg = array(
            'theme'        => 'dark',
            'show_verdict' => true,
            'show_scores'  => true,
            'show_comment' => true,
            'show_best'    => false,
            'max_cols'     => 1,
            'enable_vote'  => true,
        );
        try {
            $options = \Typecho\Widget::widget('Widget_Options');
            $p = $options->plugin('XujingCompare');
            if (isset($p->theme) && $p->theme) {
                $cfg['theme'] = $p->theme;
            }
            if (isset($p->show_verdict)) {
                $cfg['show_verdict'] = (bool)$p->show_verdict;
            }
            if (isset($p->show_scores)) {
                $cfg['show_scores'] = (bool)$p->show_scores;
            }
            if (isset($p->show_comment)) {
                $cfg['show_comment'] = (bool)$p->show_comment;
            }
            if (isset($p->show_best)) {
                $cfg['show_best'] = (bool)$p->show_best;
            }
            if (isset($p->max_cols) && $p->max_cols) {
                $cfg['max_cols'] = (int)$p->max_cols;
            }
            if (isset($p->enable_vote)) {
                $cfg['enable_vote'] = (bool)$p->enable_vote;
            }
        } catch (\Exception $e) {
            // 配置读取失败时使用默认值
        }
        return $cfg;
    }

    /**
     * 组装一个对照块 HTML。$attrStr 为短代码属性串。
     */
    protected static function renderRun($attrStr)
    {
        $attrs = self::parseAttrs($attrStr);
        $id = isset($attrs['id']) ? preg_replace('/[^0-9a-zA-Z_-]/', '', $attrs['id']) : '';
        if ($id === '') {
            return '<p class="xujing-cmp-error">[xujing-compare] 缺少 id 参数</p>';
        }

        $file = __DIR__ . '/data/' . $id . '.json';
        if (!is_file($file)) {
            return '<p class="xujing-cmp-error">对照结果「' . htmlspecialchars($id) . '」不存在，请先在后台导入。</p>';
        }
        $raw = @file_get_contents($file);
        if ($raw === false) {
            return '<p class="xujing-cmp-error">对照结果读取失败。</p>';
        }
        $data = json_decode($raw, true);
        if (!is_array($data) || empty($data['candidates']) || !is_array($data['candidates'])) {
            return '<p class="xujing-cmp-error">对照数据格式无效。</p>';
        }

        $cfg = self::pluginConfig();

        $theme = isset($attrs['theme']) ? $attrs['theme'] : $cfg['theme'];
        $theme = $theme === 'dark' ? 'dark' : 'light';

        // hide_*="1" 表示隐藏；未写则回落全局 show_* 配置
        $showVerdict = isset($attrs['hide_verdict'])
            ? in_array($attrs['hide_verdict'], array('0', 'false', ''), true)
            : $cfg['show_verdict'];
        $showScores = isset($attrs['hide_scores'])
            ? in_array($attrs['hide_scores'], array('0', 'false', ''), true)
            : $cfg['show_scores'];
        $showComment = isset($attrs['hide_comment'])
            ? in_array($attrs['hide_comment'], array('0', 'false', ''), true)
            : $cfg['show_comment'];
        $showBest = false;
        if (isset($attrs['show_best'])) {
            $showBest = !in_array($attrs['show_best'], array('0', 'false', ''), true);
        } else {
            $showBest = !empty($cfg['show_best']);
        }

        $cols = isset($attrs['cols']) ? max(1, min(2, (int)$attrs['cols'])) : max(1, min(2, $cfg['max_cols']));
        // 默认 index 序（不按 AI 排名）；兼容 rank_by=score|snapshot
        $rankBy = isset($attrs['rank_by']) ? $attrs['rank_by'] : 'index';

        $enableVote = !empty($cfg['enable_vote']);
        if (isset($attrs['vote'])) {
            $enableVote = !in_array($attrs['vote'], array('0', 'false', ''), true);
        }

        $title = '';
        if (isset($attrs['title']) && $attrs['title'] !== '') {
            $title = $attrs['title'];
        } elseif (!empty($data['prompt'])) {
            $title = self::truncateText($data['prompt'], 24);
        }

        // 候选过滤（show / hide 按 profile 或 model 名）
        $showNames = self::nameList($attrs, 'show');
        $hideNames = self::nameList($attrs, 'hide');
        $byIndex = array();
        foreach ($data['candidates'] as $pos => $c) {
            if (!is_array($c)) {
                continue;
            }
            $profile = isset($c['profile']) ? (string)$c['profile'] : '';
            $model = isset($c['model']) ? (string)$c['model'] : '';
            if ($profile === '' && $model === '') {
                continue;
            }
            if ($showNames
                && !in_array($profile, $showNames, true)
                && !in_array($model, $showNames, true)) {
                continue;
            }
            if ($hideNames
                && (in_array($profile, $hideNames, true) || in_array($model, $hideNames, true))) {
                continue;
            }
            $idx = isset($c['index']) ? (int)$c['index'] : (int)$pos;
            $byIndex[$idx] = $c;
        }
        if (empty($byIndex)) {
            return '<p class="xujing-cmp-error">没有可显示的候选（show/hide 过滤后为空）。</p>';
        }

        $candidates = self::orderCandidates($data, $byIndex, $rankBy);

        $bestIndex = null;
        if ($showBest && isset($data['best_index']) && $data['best_index'] !== null && $data['best_index'] !== '') {
            $bestIndex = (int)$data['best_index'];
        }

        // 读者投票汇总
        $voteSummary = array();
        $myScores = array();
        $voteUrl = '';
        $voteToken = '';
        if ($enableVote) {
            require_once __DIR__ . '/Votes.php';
            Votes::ensureVisitorId();
            $candIndexes = array_keys($byIndex);
            $voteSummary = Votes::summaryFor($id, $candIndexes);
            $myScores = Votes::myScores($id);
            $voteToken = Votes::makeVoteToken($id);
            try {
                $options = \Typecho\Widget::widget('Widget_Options');
                // 不用 getTokenUrl：Typecho protect 失败会 goBack 成 HTML 200
                $voteUrl = \Typecho\Router::url(
                    'do',
                    array('action' => 'xujing-compare-action'),
                    \Typecho\Common::url('index.php', $options->rootUrl)
                );
            } catch (\Exception $e) {
                $voteUrl = '';
            }
        }

        $html = self::cssBlock();
        $html .= self::jsBlock();

        $html .= '<div class="xujing-cmp xujing-cmp-theme-' . $theme
            . ' xujing-cmp-cols-' . $cols
            . ($enableVote ? ' xujing-cmp-has-vote' : '')
            . '" data-xc-root="1" data-xc-id="' . htmlspecialchars($id) . '"'
            . ($enableVote && $voteUrl !== ''
                ? ' data-xc-vote-url="' . htmlspecialchars($voteUrl) . '"'
                    . ($voteToken !== '' ? ' data-xc-vote-token="' . htmlspecialchars($voteToken) . '"' : '')
                : '')
            . '>';

        // 工具栏 + 头部
        $html .= '<div class="xujing-cmp-head">';
        $html .= '<div class="xujing-cmp-head-main">';
        if ($title !== '') {
            $html .= '<div class="xujing-cmp-title">' . htmlspecialchars($title) . '</div>';
        }
        $metaParts = array();
        if (!empty($data['auditor'])) {
            $metaParts[] = '审计 ' . htmlspecialchars($data['auditor']);
        }
        $mode = isset($data['mode']) ? $data['mode'] : '';
        if (isset(self::$modeLabels[$mode])) {
            $metaParts[] = self::$modeLabels[$mode];
        } elseif ($mode !== '') {
            $metaParts[] = htmlspecialchars($mode);
        }
        if (!empty($data['chapter_no'])) {
            $metaParts[] = '第' . (int)$data['chapter_no'] . '章';
        }
        if (!empty($data['created_at'])) {
            $metaParts[] = htmlspecialchars(date('Y-m-d H:i', (int)($data['created_at'] / 1000)));
        }
        $metaParts[] = count($candidates) . ' 个候选';
        if ($metaParts) {
            $html .= '<div class="xujing-cmp-meta">';
            foreach ($metaParts as $mp) {
                $html .= '<span class="xujing-cmp-pill">' . $mp . '</span>';
            }
            $html .= '</div>';
        }
        $html .= '</div>';
        $html .= '<div class="xujing-cmp-toolbar" role="group" aria-label="显示调整">';
        if ($enableVote) {
            $html .= '<button type="button" class="xujing-cmp-tb-btn is-active" data-xc-sort="index" title="按原文顺序">原文序</button>';
            $html .= '<button type="button" class="xujing-cmp-tb-btn" data-xc-sort="vote" title="按读者均分从高到低">读者均分</button>';
        }
        $html .= '<button type="button" class="xujing-cmp-tb-btn" data-xc-fs="-" title="缩小字号">A−</button>';
        $html .= '<button type="button" class="xujing-cmp-tb-btn" data-xc-fs="+" title="放大字号">A+</button>';
        $html .= '<button type="button" class="xujing-cmp-tb-btn" data-xc-theme title="切换明/暗">明/暗</button>';
        $html .= '</div>';
        $html .= '</div>';

        // 完整发送内容：system + user prompt
        $systemText = isset($data['system']) ? trim((string)$data['system']) : '';
        $promptText = isset($data['prompt']) ? trim((string)$data['prompt']) : '';
        if ($systemText !== '' || $promptText !== '') {
            $html .= '<div class="xujing-cmp-prompts">';
            $html .= '<div class="xujing-cmp-prompts-title">发送内容</div>';
            if ($systemText !== '') {
                $html .= self::renderPromptBlock('System', $systemText);
            }
            if ($promptText !== '') {
                $html .= self::renderPromptBlock('User / 任务', $promptText);
            }
            $html .= '</div>';
        }

        // 总评
        if ($showVerdict && !empty($data['verdict'])) {
            $html .= '<div class="xujing-cmp-verdict">';
            $html .= '<span class="xujing-cmp-verdict-label">总评</span>';
            $html .= '<div class="xujing-cmp-verdict-text">' . htmlspecialchars($data['verdict']) . '</div>';
            $html .= '</div>';
        }

        // 候选条（展示顺序，非 AI 排名）
        $html .= '<div class="xujing-cmp-rank"><span class="xujing-cmp-rank-label">候选</span>';
        $rank = 1;
        foreach ($candidates as $c) {
            $label = self::candidateLabel($c);
            $isBest = $showBest && $bestIndex !== null && isset($c['index']) && (int)$c['index'] === $bestIndex;
            $html .= '<span class="xujing-cmp-chip' . ($isBest ? ' xujing-cmp-chip-best' : '') . '">';
            $html .= '<span class="xujing-cmp-medal">' . $rank . '</span>';
            $html .= '<span>' . htmlspecialchars($label);
            if ($isBest) {
                $html .= ' · 最佳';
            }
            $html .= '</span>';
            if ($showScores && isset($c['score']['overall'])) {
                $html .= '<span class="xujing-cmp-chip-score">' . self::num($c['score']['overall']) . '</span>';
            }
            $html .= '</span>';
            $rank++;
        }
        $html .= '</div>';

        // 候选网格（默认单列）
        $html .= '<div class="xujing-cmp-grid" style="--xujing-cols:' . $cols . '">';
        $rank = 1;
        foreach ($candidates as $c) {
            $label = self::candidateLabel($c);
            $candIdx = isset($c['index']) ? (int)$c['index'] : ($rank - 1);
            $candKey = (string)$candIdx;
            $isBest = $showBest && $bestIndex !== null && (int)$candIdx === $bestIndex;

            $vAvg = 0.0;
            $vCount = 0;
            if ($enableVote && isset($voteSummary[$candKey])) {
                $vAvg = (float)$voteSummary[$candKey]['avg'];
                $vCount = (int)$voteSummary[$candKey]['count'];
            }
            $myScore = null;
            if ($enableVote && isset($myScores[$candKey])) {
                $myScore = (float)$myScores[$candKey];
            }

            $html .= '<article class="xujing-cmp-pane' . ($isBest ? ' xujing-cmp-best' : '') . '"'
                . ' data-xc-cand="' . $candIdx . '"'
                . ' data-xc-order="' . $rank . '"'
                . ' data-xc-vote-avg="' . htmlspecialchars(self::num($vAvg)) . '"'
                . ' data-xc-vote-count="' . $vCount . '">';

            // 标题区仅模型名；展开后由 JS 固定条吸顶（不依赖 CSS sticky）
            $html .= '<header class="xujing-cmp-pane-head" data-xc-pane-head="1">';
            $html .= '<div class="xujing-cmp-pane-id">';
            $html .= '<span class="xujing-cmp-medal" data-xc-medal>' . $rank . '</span>';
            $html .= '<span class="xujing-cmp-profile" data-xc-name title="' . htmlspecialchars($label) . '">'
                . htmlspecialchars($label) . '</span>';
            if ($isBest) {
                $html .= '<span class="xujing-cmp-badge">最佳</span>';
            }
            $html .= '</div>';
            $html .= '<div class="xujing-cmp-pane-scorebox">';
            if ($enableVote) {
                $html .= '<div class="xujing-cmp-reader-score" data-xc-reader="1">';
                if ($vCount > 0) {
                    $html .= '<span class="xujing-cmp-reader-num" data-xc-avg>'
                        . htmlspecialchars(self::num($vAvg)) . '</span>';
                } else {
                    $html .= '<span class="xujing-cmp-reader-num is-empty" data-xc-avg>—</span>';
                }
                $html .= '<span class="xujing-cmp-reader-cap">读者均分</span>';
                $html .= '<span class="xujing-cmp-reader-count" data-xc-count>'
                    . ($vCount > 0 ? ($vCount . ' 票') : '') . '</span>';
                $html .= '</div>';
            }
            if ($showScores && isset($c['score']['overall'])) {
                $html .= '<div class="xujing-cmp-ai-score">';
                $html .= '<span class="xujing-cmp-score-num">' . self::num($c['score']['overall']) . '</span>';
                $html .= '<span class="xujing-cmp-score-cap">AI overall</span>';
                $html .= '</div>';
            }
            $html .= '<button type="button" class="xujing-cmp-collapse-btn" data-xc-collapse title="收起正文">收起</button>';
            $html .= '</div>';
            $html .= '</header>';

            if ($enableVote) {
                $rangeVal = $myScore !== null ? $myScore : 7.0;
                $html .= '<div class="xujing-cmp-vote" data-xc-vote-panel="1">';
                $html .= '<div class="xujing-cmp-vote-row">';
                $html .= '<label class="xujing-cmp-vote-label">打分'
                    . '<span class="xujing-cmp-vote-pick" data-xc-pick>'
                    . htmlspecialchars(self::num($rangeVal))
                    . '</span></label>';
                $html .= '<input type="range" class="xujing-cmp-vote-range" min="0" max="10" step="0.1"'
                    . ' value="' . htmlspecialchars(self::num($rangeVal)) . '"'
                    . ' data-xc-range aria-label="读者评分 0 到 10">';
                $html .= '<button type="button" class="xujing-cmp-vote-btn" data-xc-vote-submit>'
                    . ($myScore !== null ? '改分' : '投票')
                    . '</button>';
                $html .= '</div>';
                $html .= '<div class="xujing-cmp-vote-meta">';
                if ($myScore !== null) {
                    $html .= '<span class="xujing-cmp-vote-mine" data-xc-mine>我的 '
                        . htmlspecialchars(self::num($myScore)) . '</span>';
                } else {
                    $html .= '<span class="xujing-cmp-vote-mine is-empty" data-xc-mine></span>';
                }
                $html .= '<span class="xujing-cmp-vote-msg" data-xc-msg></span>';
                $html .= '</div>';
                $html .= '</div>';
            }

            if ($showScores && !empty($c['score'])) {
                $html .= '<div class="xujing-cmp-score-card">';
                if (!empty($c['score']['scores']) && is_array($c['score']['scores'])) {
                    $html .= '<div class="xujing-cmp-dims">';
                    foreach ($c['score']['scores'] as $k => $v) {
                        $pct = self::dimBarPct($v);
                        $html .= '<div class="xujing-cmp-dim">';
                        $html .= '<span class="xujing-cmp-dim-name" title="' . htmlspecialchars($k) . '">'
                            . htmlspecialchars($k) . '</span>';
                        $html .= '<span class="xujing-cmp-dim-track"><i style="--p:' . $pct . '%"></i></span>';
                        $html .= '<b class="xujing-cmp-dim-val">' . htmlspecialchars(self::num($v)) . '</b>';
                        $html .= '</div>';
                    }
                    $html .= '</div>';
                }
                if ($showComment && !empty($c['score']['comment'])) {
                    $html .= '<p class="xujing-cmp-comment">' . htmlspecialchars($c['score']['comment']) . '</p>';
                }
                $tags = '';
                if (!empty($c['score']['strengths']) && is_array($c['score']['strengths'])) {
                    foreach ($c['score']['strengths'] as $s) {
                        $s = trim((string)$s);
                        if ($s === '') {
                            continue;
                        }
                        $tags .= '<span class="xujing-cmp-tag xujing-cmp-tag-pro">'
                            . '<span class="xujing-cmp-tag-k">优点</span>'
                            . htmlspecialchars($s)
                            . '</span>';
                    }
                }
                if (!empty($c['score']['weaknesses']) && is_array($c['score']['weaknesses'])) {
                    foreach ($c['score']['weaknesses'] as $s) {
                        $s = trim((string)$s);
                        if ($s === '') {
                            continue;
                        }
                        $tags .= '<span class="xujing-cmp-tag xujing-cmp-tag-con">'
                            . '<span class="xujing-cmp-tag-k">不足</span>'
                            . htmlspecialchars($s)
                            . '</span>';
                    }
                }
                if ($tags !== '') {
                    $html .= '<div class="xujing-cmp-tags">' . $tags . '</div>';
                }
                $html .= '</div>';
            }

            $body = isset($c['text']) ? (string)$c['text'] : '';
            if ($body !== '') {
                // 一律折叠缩略（约 1 行），默认只突出模型名；点展开看全文
                $wrapClass = 'xujing-cmp-body-wrap is-collapsible';
                $toggleId = 'xujing-cmp-body-' . $id . '-' . $rank;
                $html .= '<div class="' . $wrapClass . '">';
                $html .= '<input type="checkbox" class="xujing-cmp-expand-input" id="'
                    . htmlspecialchars($toggleId) . '">';
                $html .= '<div class="xujing-cmp-body">' . self::formatBodyHtml($body) . '</div>';
                $html .= '<label class="xujing-cmp-body-toggle" for="'
                    . htmlspecialchars($toggleId) . '">'
                    . '<span class="xujing-cmp-expand-more">展开全文</span>'
                    . '<span class="xujing-cmp-expand-less">收起</span>'
                    . '</label>';
                $html .= '</div>';
            }
            $html .= '</article>';
            $rank++;
        }
        $html .= '</div>';

        // 共享固定条：结构与 pane-head 一致（左序号+模型名，右读者均分+收起）
        $html .= '<div class="xujing-cmp-stickbar" data-xc-stickbar hidden aria-hidden="true">';
        $html .= '<div class="xujing-cmp-stickbar-inner xujing-cmp-pane-head">';
        $html .= '<div class="xujing-cmp-pane-id">';
        $html .= '<span class="xujing-cmp-medal" data-xc-sb-medal></span>';
        $html .= '<span class="xujing-cmp-profile" data-xc-sb-name></span>';
        $html .= '<span class="xujing-cmp-badge" data-xc-sb-badge hidden>最佳</span>';
        $html .= '</div>';
        $html .= '<div class="xujing-cmp-pane-scorebox">';
        $html .= '<div class="xujing-cmp-reader-score" data-xc-sb-reader hidden>';
        $html .= '<span class="xujing-cmp-reader-num is-empty" data-xc-sb-avg>—</span>';
        $html .= '<span class="xujing-cmp-reader-cap">读者均分</span>';
        $html .= '<span class="xujing-cmp-reader-count" data-xc-sb-count></span>';
        $html .= '</div>';
        $html .= '<div class="xujing-cmp-ai-score" data-xc-sb-ai hidden>';
        $html .= '<span class="xujing-cmp-score-num" data-xc-sb-ai-num></span>';
        $html .= '<span class="xujing-cmp-score-cap">AI overall</span>';
        $html .= '</div>';
        $html .= '<button type="button" class="xujing-cmp-collapse-btn is-stick" data-xc-collapse title="收起正文">收起</button>';
        $html .= '</div>';
        $html .= '</div>';
        $html .= '</div>';

        $html .= '</div>';
        return $html;
    }

    /**
     * 正文转义后按空行/换行拆成段落。
     */
    protected static function formatBodyHtml($text)
    {
        $text = str_replace(array("\r\n", "\r"), "\n", (string)$text);
        $text = trim($text);
        if ($text === '') {
            return '';
        }

        $blocks = preg_split("/\n{2,}/", $text);
        if (!is_array($blocks) || !$blocks) {
            $blocks = array($text);
        }

        $html = '';
        foreach ($blocks as $block) {
            $block = trim($block);
            if ($block === '') {
                continue;
            }
            $lines = preg_split("/\n/", $block);
            $parts = array();
            if (is_array($lines)) {
                foreach ($lines as $line) {
                    $parts[] = htmlspecialchars($line);
                }
            } else {
                $parts[] = htmlspecialchars($block);
            }
            $html .= '<p>' . implode('<br>', $parts) . '</p>';
        }
        return $html;
    }

    /**
     * 维度分 0–10 → 进度条百分比（clamp）。
     */
    protected static function dimBarPct($v)
    {
        $f = (float)$v;
        if ($f < 0) {
            $f = 0;
        }
        if ($f > 10) {
            $f = 10;
        }
        return (int)round($f * 10);
    }

    /**
     * 短代码布尔覆盖：未给出时回落全局配置。
     */
    protected static function boolAttr($attrs, $key, $default)
    {
        if (isset($attrs[$key])) {
            return !in_array($attrs[$key], array('0', 'false', ''), true);
        }
        return $default;
    }

    /**
     * 解析 show / hide 名单为数组。
     */
    protected static function nameList($attrs, $key)
    {
        if (!isset($attrs[$key]) || $attrs[$key] === '') {
            return array();
        }
        $out = array();
        foreach (explode(',', $attrs[$key]) as $n) {
            $n = trim($n);
            if ($n !== '') {
                $out[] = $n;
            }
        }
        return $out;
    }

    /**
     * 候选主标题：优先真实 model，空则回退 profile。
     */
    public static function candidateLabel($c)
    {
        $model = isset($c['model']) ? trim((string)$c['model']) : '';
        if ($model !== '') {
            return $model;
        }
        return isset($c['profile']) ? trim((string)$c['profile']) : '';
    }

    /**
     * 渲染 system / user 提示词块（默认折叠摘要）。
     */
    protected static function renderPromptBlock($label, $text)
    {
        $text = (string)$text;
        $len = function_exists('mb_strlen') ? mb_strlen($text, 'UTF-8') : strlen($text);
        $html = '<div class="xujing-cmp-prompt">';
        if ($len > 96) {
            $html .= '<details>';
            $html .= '<summary>';
            $html .= '<span class="xujing-cmp-prompt-label">' . htmlspecialchars($label) . '</span>';
            $html .= '<span class="xujing-cmp-prompt-excerpt">'
                . htmlspecialchars(self::truncateText($text, 96))
                . '</span>';
            $html .= '</summary>';
            $html .= '<div class="xujing-cmp-prompt-full">' . htmlspecialchars($text) . '</div>';
            $html .= '</details>';
        } else {
            $html .= '<div class="xujing-cmp-prompt-simple xujing-cmp-prompt-summary">';
            $html .= '<span class="xujing-cmp-prompt-label">' . htmlspecialchars($label) . '</span>';
            $html .= '<span class="xujing-cmp-prompt-full-inline">' . htmlspecialchars($text) . '</span>';
            $html .= '</div>';
        }
        $html .= '</div>';
        return $html;
    }

    /**
     * 候选排序：
     * - index（默认）：按候选 index 升序
     * - score：overall 降序
     * - snapshot：快照 ranking，其余按 index
     */
    protected static function orderCandidates($data, $byIndex, $rankBy)
    {
        if ($rankBy === 'score') {
            uasort($byIndex, function ($a, $b) {
                $sa = isset($a['score']['overall']) ? (float)$a['score']['overall'] : -1.0;
                $sb = isset($b['score']['overall']) ? (float)$b['score']['overall'] : -1.0;
                if ($sb > $sa) {
                    return 1;
                }
                if ($sb < $sa) {
                    return -1;
                }
                return 0;
            });
            return array_values($byIndex);
        }

        if ($rankBy === 'snapshot' && !empty($data['ranking']) && is_array($data['ranking'])) {
            $ordered = array();
            foreach ($data['ranking'] as $idx) {
                $idx = (int)$idx;
                if (isset($byIndex[$idx])) {
                    $ordered[] = $byIndex[$idx];
                    unset($byIndex[$idx]);
                }
            }
            ksort($byIndex, SORT_NUMERIC);
            foreach ($byIndex as $c) {
                $ordered[] = $c;
            }
            return $ordered;
        }

        // 默认：index 升序
        ksort($byIndex, SORT_NUMERIC);
        return array_values($byIndex);
    }

    /**
     * 增量合并：把 incoming 的候选追加到 base（保留 base 的 prompt/system/verdict）。
     *
     * @return array{base: array, added: int}
     */
    public static function mergeSnapshots($base, $incoming)
    {
        $base = self::normalizeSnapshot($base);
        $incoming = self::normalizeSnapshot($incoming);

        $maxIdx = -1;
        if (!empty($base['candidates']) && is_array($base['candidates'])) {
            foreach ($base['candidates'] as $c) {
                if (isset($c['index']) && (int)$c['index'] > $maxIdx) {
                    $maxIdx = (int)$c['index'];
                }
            }
        } else {
            $base['candidates'] = array();
        }

        $added = 0;
        $next = $maxIdx + 1;
        if (!empty($incoming['candidates']) && is_array($incoming['candidates'])) {
            foreach ($incoming['candidates'] as $c) {
                if (!is_array($c)) {
                    continue;
                }
                $c['index'] = $next;
                $base['candidates'][] = $c;
                $next++;
                $added++;
            }
        }

        // generators 并集（保留 profile 名作内部引用）
        $gens = array();
        foreach (array($base, $incoming) as $src) {
            if (!empty($src['generators']) && is_array($src['generators'])) {
                foreach ($src['generators'] as $g) {
                    $g = trim((string)$g);
                    if ($g !== '' && !in_array($g, $gens, true)) {
                        $gens[] = $g;
                    }
                }
            }
        }
        // 也从候选 profile 补全
        foreach ($base['candidates'] as $c) {
            if (!empty($c['profile'])) {
                $g = trim((string)$c['profile']);
                if ($g !== '' && !in_array($g, $gens, true)) {
                    $gens[] = $g;
                }
            }
        }
        $base['generators'] = $gens;

        // ranking 按 index 顺序重写（不按 AI 分）
        $ranking = array();
        foreach ($base['candidates'] as $c) {
            if (isset($c['index'])) {
                $ranking[] = (int)$c['index'];
            }
        }
        $base['ranking'] = $ranking;
        // 保留 base 的 best_index / verdict，不自动覆盖

        return array('base' => $base, 'added' => $added);
    }

    /**
     * 前台 CSS：整个页面只注入一次。
     */
    protected static function cssBlock()
    {
        if (self::$cssInjected) {
            return '';
        }
        self::$cssInjected = true;
        try {
            $url = \Typecho\Widget::widget('Widget_Options')->pluginUrl . '/XujingCompare/assets/compare.css';
        } catch (\Exception $e) {
            $url = '';
        }
        if ($url === '') {
            return '';
        }
        $ver = '20260809b';
        $cssPath = __DIR__ . '/assets/compare.css';
        if (is_file($cssPath)) {
            $mtime = @filemtime($cssPath);
            if ($mtime) {
                $ver = (string)$mtime;
            }
        }
        return '<link rel="stylesheet" href="' . htmlspecialchars($url) . '?v=' . htmlspecialchars($ver) . '">';
    }

    /**
     * 前台字号/主题/投票/吸顶脚本：整页只注入一次。
     */
    protected static function jsBlock()
    {
        if (self::$jsInjectedFlag) {
            return '';
        }
        self::$jsInjectedFlag = true;
        return <<<'JS'
<script>
(function(){
  if (window.__xujingCmpToolbar) return;
  window.__xujingCmpToolbar = 1;
  var FS_KEY = 'xujing-cmp-fs';
  var TH_KEY = 'xujing-cmp-theme';
  var SORT_KEY = 'xujing-cmp-vote-sort';
  var FS_MIN = 0.8, FS_MAX = 1.6, FS_STEP = 0.05, FS_DEF = 0.92;
  var activePane = null;
  var stickRaf = 0;

  function readFs(){
    try {
      var v = parseFloat(localStorage.getItem(FS_KEY));
      if (!isNaN(v) && v >= FS_MIN && v <= FS_MAX) return v;
    } catch (e) {}
    return FS_DEF;
  }
  function readTh(){
    try {
      var t = localStorage.getItem(TH_KEY);
      if (t === 'dark' || t === 'light') return t;
    } catch (e) {}
    return null;
  }
  function readSort(){
    try {
      var s = localStorage.getItem(SORT_KEY);
      if (s === 'vote' || s === 'index') return s;
    } catch (e) {}
    return 'index';
  }
  function fmtNum(v){
    var n = Math.round(Number(v) * 10) / 10;
    if (isNaN(n)) return '0';
    return (Math.round(n) === n) ? String(n) : n.toFixed(1);
  }
  function applyRoot(root){
    if (!root) return;
    var fs = readFs();
    root.style.setProperty('--xc-fs', fs + 'rem');
    var th = readTh();
    if (th) {
      root.classList.remove('xujing-cmp-theme-light', 'xujing-cmp-theme-dark');
      root.classList.add('xujing-cmp-theme-' + th);
    }
  }
  function applyAll(){
    var list = document.querySelectorAll('.xujing-cmp[data-xc-root]');
    for (var i = 0; i < list.length; i++) applyRoot(list[i]);
  }
  function setSortUi(root, mode){
    var btns = root.querySelectorAll('[data-xc-sort]');
    for (var i = 0; i < btns.length; i++) {
      if (btns[i].getAttribute('data-xc-sort') === mode) {
        btns[i].classList.add('is-active');
      } else {
        btns[i].classList.remove('is-active');
      }
    }
  }
  function sortPanes(root, mode){
    var grid = root.querySelector('.xujing-cmp-grid');
    if (!grid) return;
    var panes = Array.prototype.slice.call(grid.querySelectorAll('.xujing-cmp-pane'));
    if (!panes.length) return;
    panes.sort(function(a, b){
      if (mode === 'vote') {
        var ca = parseInt(a.getAttribute('data-xc-vote-count') || '0', 10) || 0;
        var cb = parseInt(b.getAttribute('data-xc-vote-count') || '0', 10) || 0;
        var aa = parseFloat(a.getAttribute('data-xc-vote-avg') || '0') || 0;
        var ab = parseFloat(b.getAttribute('data-xc-vote-avg') || '0') || 0;
        if (ca === 0 && cb > 0) return 1;
        if (cb === 0 && ca > 0) return -1;
        if (ab !== aa) return ab - aa;
        if (cb !== ca) return cb - ca;
      }
      var oa = parseInt(a.getAttribute('data-xc-order') || '0', 10) || 0;
      var ob = parseInt(b.getAttribute('data-xc-order') || '0', 10) || 0;
      return oa - ob;
    });
    for (var i = 0; i < panes.length; i++) {
      grid.appendChild(panes[i]);
      var medal = panes[i].querySelector('.xujing-cmp-pane-id .xujing-cmp-medal');
      if (medal) medal.textContent = String(i + 1);
    }
    setSortUi(root, mode);
    updateStickbar();
  }
  function applySortAll(){
    var mode = readSort();
    var list = document.querySelectorAll('.xujing-cmp.xujing-cmp-has-vote');
    for (var i = 0; i < list.length; i++) sortPanes(list[i], mode);
  }
  function updatePaneVote(pane, avg, count, myScore){
    if (!pane) return;
    pane.setAttribute('data-xc-vote-avg', fmtNum(avg));
    pane.setAttribute('data-xc-vote-count', String(count || 0));
    var num = pane.querySelector('[data-xc-avg]');
    var cnt = pane.querySelector('[data-xc-count]');
    if (num) {
      if (count > 0) {
        num.textContent = fmtNum(avg);
        num.classList.remove('is-empty');
      } else {
        num.textContent = '—';
        num.classList.add('is-empty');
      }
    }
    if (cnt) cnt.textContent = count > 0 ? (count + ' 票') : '';
    if (myScore != null) {
      var mine = pane.querySelector('[data-xc-mine]');
      if (mine) {
        mine.textContent = '我的 ' + fmtNum(myScore);
        mine.classList.remove('is-empty');
      }
      var btn = pane.querySelector('[data-xc-vote-submit]');
      if (btn) btn.textContent = '改分';
      var range = pane.querySelector('[data-xc-range]');
      var pick = pane.querySelector('[data-xc-pick]');
      if (range) range.value = String(fmtNum(myScore));
      if (pick) pick.textContent = fmtNum(myScore);
    }
  }
  function voteUrlWithDo(base, doName){
    if (!base) return '';
    return base + (base.indexOf('?') >= 0 ? '&' : '?') + 'do=' + encodeURIComponent(doName);
  }
  function parseJsonSafe(text){
    if (text == null) return null;
    var s = String(text).replace(/^\uFEFF/, '').trim();
    if (!s) return null;
    try { return JSON.parse(s); } catch (e) {}
    // 容错：响应被包了一层 HTML/notice 时，抠出首个 JSON 对象
    var i = s.indexOf('{');
    var j = s.lastIndexOf('}');
    if (i >= 0 && j > i) {
      try { return JSON.parse(s.slice(i, j + 1)); } catch (e2) {}
    }
    return null;
  }
  function submitVote(root, pane){
    var url = root.getAttribute('data-xc-vote-url') || '';
    var id = root.getAttribute('data-xc-id') || '';
    var token = root.getAttribute('data-xc-vote-token') || '';
    var cand = pane.getAttribute('data-xc-cand');
    var range = pane.querySelector('[data-xc-range]');
    var msg = pane.querySelector('[data-xc-msg]');
    var btn = pane.querySelector('[data-xc-vote-submit]');
    if (!url || !id || cand == null || !range) {
      if (msg) { msg.textContent = '投票接口未就绪'; msg.className = 'xujing-cmp-vote-msg is-err'; }
      return;
    }
    if (!token) {
      if (msg) { msg.textContent = '缺少投票凭证，请刷新页面'; msg.className = 'xujing-cmp-vote-msg is-err'; }
      return;
    }
    var score = parseFloat(range.value);
    if (isNaN(score)) score = 0;
    if (btn) { btn.disabled = true; btn.classList.add('is-busy'); }
    if (msg) { msg.textContent = '提交中…'; msg.className = 'xujing-cmp-vote-msg'; }
    var body = 'id=' + encodeURIComponent(id)
      + '&cand=' + encodeURIComponent(cand)
      + '&score=' + encodeURIComponent(fmtNum(score))
      + '&token=' + encodeURIComponent(token);
    fetch(voteUrlWithDo(url, 'vote'), {
      method: 'POST',
      credentials: 'same-origin',
      redirect: 'follow',
      headers: {
        'Content-Type': 'application/x-www-form-urlencoded; charset=UTF-8',
        'Accept': 'application/json, text/plain, */*',
        'X-Requested-With': 'XMLHttpRequest'
      },
      body: body
    }).then(function(r){
      return r.text().then(function(text){
        return { status: r.status, ok: r.ok, j: parseJsonSafe(text), text: text };
      });
    }).then(function(res){
      if (!res.j) {
        var hint = '服务器返回异常';
        var sample = (res.text || '').replace(/\s+/g, ' ').slice(0, 80);
        if (res.status === 403) hint = '安全校验失败，请刷新页面后重试';
        else if (res.status === 404) hint = '投票接口不存在，请后台停用再启用插件';
        else if (sample.indexOf('<!DOCTYPE') >= 0 || sample.indexOf('<html') >= 0) {
          hint = '接口返回了网页而非 JSON，请后台停用再启用插件后重试';
        } else if (res.status) hint = '服务器返回异常 (' + res.status + ')';
        if (msg) { msg.textContent = hint; msg.className = 'xujing-cmp-vote-msg is-err'; }
        return;
      }
      if (!res.j.ok) {
        var err = res.j.error ? res.j.error : '投票失败';
        if (msg) { msg.textContent = err; msg.className = 'xujing-cmp-vote-msg is-err'; }
        return;
      }
      updatePaneVote(pane, res.j.avg, res.j.count, res.j.my_score);
      if (res.j.summary) {
        var panes = root.querySelectorAll('.xujing-cmp-pane');
        for (var i = 0; i < panes.length; i++) {
          var k = panes[i].getAttribute('data-xc-cand');
          if (k != null && res.j.summary[k]) {
            var s = res.j.summary[k];
            if (panes[i] !== pane) {
              updatePaneVote(panes[i], s.avg, s.count, null);
            } else {
              panes[i].setAttribute('data-xc-vote-avg', fmtNum(s.avg));
              panes[i].setAttribute('data-xc-vote-count', String(s.count || 0));
            }
          }
        }
      }
      if (msg) { msg.textContent = '已记录'; msg.className = 'xujing-cmp-vote-msg is-ok'; }
      if (readSort() === 'vote') sortPanes(root, 'vote');
      // 吸顶条同步均分
      if (activePane) fillStickbar(rootOf(activePane) || root, activePane);
    }).catch(function(){
      if (msg) { msg.textContent = '网络错误'; msg.className = 'xujing-cmp-vote-msg is-err'; }
    }).then(function(){
      if (btn) { btn.disabled = false; btn.classList.remove('is-busy'); }
    });
  }

  function rootOf(el){
    return el && el.closest ? el.closest('.xujing-cmp[data-xc-root]') : null;
  }
  function stickbarOf(root){
    if (!root) return null;
    var id = root.getAttribute('data-xc-id') || '';
    // 优先 body 上已挂出的条（避免主题 transform 破坏 fixed）
    if (id) {
      var moved = document.querySelector('.xujing-cmp-stickbar[data-xc-root-id="' + id + '"]');
      if (moved) return moved;
    }
    return root.querySelector('[data-xc-stickbar]');
  }
  function ensureStickbarOnBody(root, bar){
    if (!root || !bar) return bar;
    var id = root.getAttribute('data-xc-id') || '';
    bar.setAttribute('data-xc-root-id', id);
    // 同步主题 class，fixed 到 body 后仍用对照配色
    bar.classList.remove('xujing-cmp-theme-light', 'xujing-cmp-theme-dark');
    if (root.classList.contains('xujing-cmp-theme-dark')) {
      bar.classList.add('xujing-cmp-theme-dark');
    } else {
      bar.classList.add('xujing-cmp-theme-light');
    }
    var fs = root.style.getPropertyValue('--xc-fs');
    if (fs) bar.style.setProperty('--xc-fs', fs);
    if (bar.parentNode !== document.body) {
      document.body.appendChild(bar);
    }
    return bar;
  }
  function hideStickbar(root){
    var bar = stickbarOf(root);
    if (!bar) return;
    bar.hidden = true;
    bar.setAttribute('aria-hidden', 'true');
    bar.classList.remove('is-visible');
    bar.removeAttribute('data-xc-for-pane');
  }
  function fillStickbar(root, pane){
    var bar = stickbarOf(root);
    if (!bar || !pane) return bar;
    bar = ensureStickbarOnBody(root, bar);

    var medalEl = pane.querySelector('[data-xc-medal]') || pane.querySelector('.xujing-cmp-medal');
    var nameEl = pane.querySelector('[data-xc-name]') || pane.querySelector('.xujing-cmp-profile');
    var sbMedal = bar.querySelector('[data-xc-sb-medal]');
    var sbName = bar.querySelector('[data-xc-sb-name]');
    if (sbMedal) sbMedal.textContent = medalEl ? medalEl.textContent : '';
    if (sbName) sbName.textContent = nameEl ? nameEl.textContent : '';

    // 最佳徽章
    var badge = pane.querySelector('.xujing-cmp-badge');
    var sbBadge = bar.querySelector('[data-xc-sb-badge]');
    if (sbBadge) {
      if (badge) {
        sbBadge.hidden = false;
        sbBadge.textContent = badge.textContent || '最佳';
      } else {
        sbBadge.hidden = true;
      }
    }

    // 读者均分（与卡片头一致）
    var reader = pane.querySelector('[data-xc-reader]');
    var sbReader = bar.querySelector('[data-xc-sb-reader]');
    if (sbReader) {
      if (reader) {
        sbReader.hidden = false;
        var avgEl = reader.querySelector('[data-xc-avg]');
        var cntEl = reader.querySelector('[data-xc-count]');
        var sbAvg = bar.querySelector('[data-xc-sb-avg]');
        var sbCnt = bar.querySelector('[data-xc-sb-count]');
        if (sbAvg && avgEl) {
          sbAvg.textContent = avgEl.textContent || '—';
          if (avgEl.classList.contains('is-empty')) sbAvg.classList.add('is-empty');
          else sbAvg.classList.remove('is-empty');
        }
        if (sbCnt && cntEl) sbCnt.textContent = cntEl.textContent || '';
      } else {
        sbReader.hidden = true;
      }
    }

    // AI overall（有则同步）
    var ai = pane.querySelector('.xujing-cmp-ai-score');
    var sbAi = bar.querySelector('[data-xc-sb-ai]');
    if (sbAi) {
      if (ai) {
        sbAi.hidden = false;
        var aiNum = ai.querySelector('.xujing-cmp-score-num');
        var sbAiNum = bar.querySelector('[data-xc-sb-ai-num]');
        if (sbAiNum && aiNum) sbAiNum.textContent = aiNum.textContent || '';
      } else {
        sbAi.hidden = true;
      }
    }

    // 最佳高亮描边
    if (pane.classList.contains('xujing-cmp-best')) {
      bar.classList.add('xujing-cmp-best');
    } else {
      bar.classList.remove('xujing-cmp-best');
    }

    bar.setAttribute('data-xc-for-pane', pane.getAttribute('data-xc-cand') || '');
    return bar;
  }
  function positionStickbar(root, bar){
    if (!root || !bar) return;
    var rect = root.getBoundingClientRect();
    var left = Math.max(0, Math.round(rect.left));
    var width = Math.round(Math.min(rect.width, (window.innerWidth || document.documentElement.clientWidth) - left));
    if (width < 120) {
      left = 8;
      width = Math.max(120, (window.innerWidth || 320) - 16);
    }
    bar.style.left = left + 'px';
    bar.style.width = width + 'px';
    bar.style.right = 'auto';
    bar.style.top = '0px';
  }
  function updateStickbar(){
    stickRaf = 0;
    if (!activePane || !activePane.classList.contains('is-reading')) {
      var roots = document.querySelectorAll('.xujing-cmp[data-xc-root]');
      for (var i = 0; i < roots.length; i++) hideStickbar(roots[i]);
      // 也隐藏已挂到 body 的孤儿条
      var orphans = document.querySelectorAll('body > .xujing-cmp-stickbar');
      for (var j = 0; j < orphans.length; j++) {
        orphans[j].hidden = true;
        orphans[j].classList.remove('is-visible');
      }
      return;
    }
    var root = rootOf(activePane);
    if (!root) return;
    var bar = fillStickbar(root, activePane);
    if (!bar) return;
    var head = activePane.querySelector('[data-xc-pane-head]');
    var paneRect = activePane.getBoundingClientRect();
    var headRect = head ? head.getBoundingClientRect() : paneRect;
    var barH = bar.offsetHeight || 48;
    var headOut = headRect.bottom < 4;
    var paneStill = paneRect.bottom > barH + 8;
    if (headOut && paneStill) {
      positionStickbar(root, bar);
      bar.hidden = false;
      bar.setAttribute('aria-hidden', 'false');
      bar.classList.add('is-visible');
    } else {
      hideStickbar(root);
    }
  }
  function scheduleStick(){
    if (stickRaf) return;
    stickRaf = (window.requestAnimationFrame
      ? requestAnimationFrame(updateStickbar)
      : setTimeout(updateStickbar, 16));
  }
  function collapseOtherPanes(except){
    var panes = document.querySelectorAll('.xujing-cmp-pane.is-reading');
    for (var i = 0; i < panes.length; i++) {
      if (panes[i] === except) continue;
      var inp = panes[i].querySelector('.xujing-cmp-expand-input');
      if (inp) inp.checked = false;
      panes[i].classList.remove('is-reading');
      var r = rootOf(panes[i]);
      if (r) hideStickbar(r);
    }
  }
  function syncReadingState(pane){
    if (!pane) return;
    var inp = pane.querySelector('.xujing-cmp-expand-input');
    var root = rootOf(pane);
    if (inp && inp.checked) {
      collapseOtherPanes(pane);
      pane.classList.add('is-reading');
      activePane = pane;
      if (root) fillStickbar(root, pane);
    } else {
      pane.classList.remove('is-reading');
      if (activePane === pane) activePane = null;
      if (root) hideStickbar(root);
    }
    scheduleStick();
  }
  function collapsePane(pane){
    if (!pane) {
      if (activePane) pane = activePane;
      else return;
    }
    var inp = pane.querySelector('.xujing-cmp-expand-input');
    if (inp) inp.checked = false;
    pane.classList.remove('is-reading');
    var root = rootOf(pane);
    if (root) hideStickbar(root);
    if (activePane === pane) activePane = null;
    try {
      if (pane.scrollIntoView) {
        pane.scrollIntoView({ behavior: 'smooth', block: 'nearest' });
      }
    } catch (e) {
      try { pane.scrollIntoView(true); } catch (e2) {}
    }
    scheduleStick();
  }
  function onClick(e){
    var t = e.target;
    if (!t || !t.getAttribute) return;

    // 固定条可能已挂到 body（不在 root 内）
    var sbBar = t.closest ? t.closest('.xujing-cmp-stickbar, [data-xc-stickbar]') : null;
    if (sbBar) {
      e.preventDefault();
      e.stopPropagation();
      collapsePane(activePane);
      return;
    }

    var root = t.closest ? t.closest('.xujing-cmp[data-xc-root]') : null;
    if (!root) return;
    var fsBtn = t.getAttribute('data-xc-fs');
    if (fsBtn === '+' || fsBtn === '-') {
      e.preventDefault();
      var cur = readFs();
      cur = fsBtn === '+' ? Math.min(FS_MAX, cur + FS_STEP) : Math.max(FS_MIN, cur - FS_STEP);
      cur = Math.round(cur * 100) / 100;
      try { localStorage.setItem(FS_KEY, String(cur)); } catch (err) {}
      applyAll();
      return;
    }
    if (t.getAttribute('data-xc-theme') !== null) {
      e.preventDefault();
      var nowDark = root.classList.contains('xujing-cmp-theme-dark');
      var next = nowDark ? 'light' : 'dark';
      try { localStorage.setItem(TH_KEY, next); } catch (err2) {}
      applyAll();
      return;
    }
    var sortMode = t.getAttribute('data-xc-sort');
    if (sortMode === 'index' || sortMode === 'vote') {
      e.preventDefault();
      try { localStorage.setItem(SORT_KEY, sortMode); } catch (err3) {}
      sortPanes(root, sortMode);
      return;
    }
    if (t.getAttribute('data-xc-vote-submit') !== null) {
      e.preventDefault();
      var paneV = t.closest ? t.closest('.xujing-cmp-pane') : null;
      if (paneV) submitVote(root, paneV);
      return;
    }
    var collapseBtn = t.closest ? t.closest('[data-xc-collapse]') : null;
    if (collapseBtn) {
      e.preventDefault();
      e.stopPropagation();
      collapsePane(collapseBtn.closest ? collapseBtn.closest('.xujing-cmp-pane') : activePane);
      return;
    }
  }
  function onInput(e){
    var t = e.target;
    if (!t || !t.getAttribute || t.getAttribute('data-xc-range') === null) return;
    var pane = t.closest ? t.closest('.xujing-cmp-pane') : null;
    if (!pane) return;
    var pick = pane.querySelector('[data-xc-pick]');
    if (pick) pick.textContent = fmtNum(t.value);
  }
  function onChange(e){
    var t = e.target;
    if (!t || !t.classList || !t.classList.contains('xujing-cmp-expand-input')) return;
    var pane = t.closest ? t.closest('.xujing-cmp-pane') : null;
    syncReadingState(pane);
  }
  function boot(){
    applyAll();
    applySortAll();
    var panes = document.querySelectorAll('.xujing-cmp-pane');
    for (var i = 0; i < panes.length; i++) syncReadingState(panes[i]);
    document.addEventListener('click', onClick, false);
    document.addEventListener('input', onInput, false);
    document.addEventListener('change', onChange, false);
    window.addEventListener('scroll', scheduleStick, true);
    window.addEventListener('resize', scheduleStick, false);
  }
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', boot);
  } else {
    boot();
  }
})();
</script>
JS;
    }

    protected static function num($v)
    {
        if (is_int($v)) {
            return (string)$v;
        }
        $f = (float)$v;
        return rtrim(rtrim(number_format($f, 1), '0'), '.');
    }

    public static function truncateText($text, $len)
    {
        $text = trim($text);
        if (function_exists('mb_substr')) {
            $out = mb_substr($text, 0, $len, 'UTF-8');
        } else {
            $out = substr($text, 0, $len);
        }
        if ($out !== $text) {
            $out .= '…';
        }
        return $out;
    }

    /**
     * 供后台读取数据文件的辅助函数。
     */
    public static function dataDir()
    {
        return __DIR__ . '/data';
    }

    public static function trashDir()
    {
        return __DIR__ . '/data/.trash';
    }

    public static function runPath($id)
    {
        return self::dataDir() . '/' . $id . '.json';
    }

    /**
     * 安全校验快照结构；合法返回 true。
     */
    public static function validSnapshot($data)
    {
        if (!is_array($data)) {
            return false;
        }
        $id = isset($data['id']) ? $data['id'] : '';
        if (preg_match('/^[0-9a-zA-Z_-]{1,64}$/', $id) !== 1) {
            return false;
        }
        if (empty($data['candidates']) || !is_array($data['candidates'])) {
            return false;
        }
        foreach ($data['candidates'] as $c) {
            if (!is_array($c)) {
                return false;
            }
            $profile = isset($c['profile']) ? trim((string)$c['profile']) : '';
            $model = isset($c['model']) ? trim((string)$c['model']) : '';
            if ($profile === '' && $model === '') {
                return false;
            }
        }
        return true;
    }

    /**
     * 规范化快照：补齐缺省字段，保证前台渲染健壮。
     */
    public static function normalizeSnapshot($data)
    {
        foreach (array('prompt', 'system', 'auditor', 'verdict', 'mode', 'created_at', 'error') as $f) {
            if (!isset($data[$f]) || !is_string($data[$f])) {
                $data[$f] = '';
            }
        }
        if (!isset($data['generators']) || !is_array($data['generators'])) {
            $data['generators'] = array();
        }
        if (!isset($data['ranking']) || !is_array($data['ranking'])) {
            $data['ranking'] = array();
        }
        if (!isset($data['best_index'])) {
            $data['best_index'] = null;
        }
        if (!isset($data['status'])) {
            $data['status'] = 'done';
        }
        if (empty($data['created_at'])) {
            $data['created_at'] = (string)(int)(microtime(true) * 1000);
        }
        foreach ($data['candidates'] as $pos => &$c) {
            if (!isset($c['index'])) {
                $c['index'] = $pos;
            }
            foreach (array('profile', 'model', 'text', 'error', 'audit_error') as $f) {
                if (!isset($c[$f]) || !is_string($c[$f])) {
                    $c[$f] = '';
                }
            }
            if (!isset($c['done'])) {
                $c['done'] = !empty($c['text']);
            }
            if (!isset($c['score']) || !is_array($c['score'])) {
                $c['score'] = null;
            }
        }
        unset($c);
        return $data;
    }
}
