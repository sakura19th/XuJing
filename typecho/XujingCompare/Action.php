<?php
namespace TypechoPlugin\XujingCompare;

if (!defined('__TYPECHO_ROOT_DIR__')) {
    exit;
}

require_once __DIR__ . '/Plugin.php';
require_once __DIR__ . '/Votes.php';

/**
 * XujingCompare 动作：后台导入/编辑 + 前台公开投票。
 * 访问入口：index.php/action/xujing-compare-action?do=xxx（Typecho 1.2+ 路由）。
 */
class Action extends \Typecho\Widget implements \Widget\ActionInterface
{
    /** @var string 注册在 actionTable 中的动作名 */
    const ACTION_NAME = 'xujing-compare-action';

    public function execute()
    {
    }

    public function action()
    {
        $do = (string)$this->request->get('do', '');

        // 公开接口：读者投票（不要求管理员；全程 JSON，不走 Typecho protect/goBack）
        if ($do === 'vote' || $do === 'votes') {
            // 尽早清缓冲，避免主题/插件先输出 HTML 污染 JSON
            self::cleanBuffers();
            if ($do === 'vote') {
                $this->voteAction();
            } else {
                $this->votesGetAction();
            }
            return;
        }

        $user = \Typecho\Widget::widget('Widget_User');
        if (!$user->pass('administrator')) {
            throw new \Typecho\Widget\Exception('无权访问', 403);
        }

        \Widget\Security::alloc()->protect();

        switch ($do) {
            case 'import':
                $this->importAction();
                break;
            case 'save':
                $this->saveAction();
                break;
            case 'delete':
                $this->deleteAction();
                break;
            case 'delete_candidate':
                $this->deleteCandidateAction();
                break;
            case 'restore':
                $this->restoreAction();
                break;
            case 'export':
                $this->exportAction();
                break;
            case 'clear_votes':
                $this->clearVotesAction();
                break;
            default:
                $this->notify('未知操作', 'error');
                $this->redirect();
        }
    }

    /**
     * POST 投票：id + cand + score + token → JSON。
     * token 为插件签名（Votes::makeVoteToken），不用 Typecho CSRF。
     */
    protected function voteAction()
    {
        try {
            $id = $this->safeId();
            $token = (string)$this->request->get('token', '');
            if ($token === '' && isset($_POST['token'])) {
                $token = (string)$_POST['token'];
            }
            if ($token === '' && isset($_GET['token'])) {
                $token = (string)$_GET['token'];
            }
            if (!Votes::verifyVoteToken($id, $token)) {
                $this->jsonOut(array(
                    'ok' => false,
                    'error' => '投票凭证无效或已过期，请刷新页面后重试',
                ), 403);
            }

            $path = Plugin::runPath($id);
            if ($id === '' || !is_file($path)) {
                $this->jsonOut(array('ok' => false, 'error' => '快照不存在'), 404);
            }

            $data = json_decode((string)@file_get_contents($path), true);
            if (!is_array($data) || empty($data['candidates']) || !is_array($data['candidates'])) {
                $this->jsonOut(array('ok' => false, 'error' => '快照无效'), 400);
            }

            $indexes = array();
            foreach ($data['candidates'] as $pos => $c) {
                if (!is_array($c)) {
                    continue;
                }
                $indexes[] = isset($c['index']) ? (int)$c['index'] : (int)$pos;
            }

            $cand = (int)$this->request->get('cand', -1);
            $score = $this->request->get('score', null);
            if ($score === null || $score === '') {
                $this->jsonOut(array('ok' => false, 'error' => '缺少 score'), 400);
            }

            $result = Votes::cast($id, $cand, $score, $indexes);
            if (isset($result['error'])) {
                $code = (strpos($result['error'], '过快') !== false) ? 429 : 400;
                $this->jsonOut(array('ok' => false, 'error' => $result['error']), $code);
            }
            $this->jsonOut($result);
        } catch (\Throwable $e) {
            $this->jsonOut(array('ok' => false, 'error' => '投票处理失败'), 500);
        } catch (\Exception $e) {
            $this->jsonOut(array('ok' => false, 'error' => '投票处理失败'), 500);
        }
    }

    /**
     * GET 投票汇总 + 当前访客 my_scores。
     */
    protected function votesGetAction()
    {
        $id = $this->safeId();
        $path = Plugin::runPath($id);
        if ($id === '' || !is_file($path)) {
            $this->jsonOut(array('ok' => false, 'error' => '快照不存在'), 404);
        }

        $data = json_decode((string)@file_get_contents($path), true);
        $indexes = array();
        if (is_array($data) && !empty($data['candidates']) && is_array($data['candidates'])) {
            foreach ($data['candidates'] as $pos => $c) {
                if (!is_array($c)) {
                    continue;
                }
                $indexes[] = isset($c['index']) ? (int)$c['index'] : (int)$pos;
            }
        }

        Votes::ensureVisitorId();
        $summary = Votes::summaryFor($id, $indexes);
        $this->jsonOut(array(
            'ok' => true,
            'id' => $id,
            'summary' => $summary,
            'my_scores' => Votes::myScores($id),
            'ranking' => Votes::rankingFromSummary($summary),
        ));
    }

    /**
     * 管理员清空某快照读者投票。
     */
    protected function clearVotesAction()
    {
        $id = $this->safeId();
        if ($id === '' || !is_file(Plugin::runPath($id))) {
            $this->notify('清空失败：快照不存在。', 'error');
            $this->redirect();
        }
        if (Votes::clear($id)) {
            $this->notify('已清空快照 ' . $id . ' 的读者投票', 'success');
        } else {
            $this->notify('清空失败：写入失败。', 'error');
        }
        $this->redirect();
    }

    protected function jsonOut($payload, $status = 200)
    {
        self::cleanBuffers();
        if (!headers_sent()) {
            http_response_code($status);
            header('Content-Type: application/json; charset=utf-8');
            header('Cache-Control: no-store');
            header('X-Content-Type-Options: nosniff');
        }
        $json = json_encode($payload, JSON_UNESCAPED_UNICODE);
        if ($json === false) {
            $json = '{"ok":false,"error":"JSON 编码失败"}';
            if (!headers_sent()) {
                http_response_code(500);
            }
        }
        echo $json;
        exit;
    }

    /**
     * 清空输出缓冲，避免主题 notice / BOM 混进 JSON。
     */
    protected static function cleanBuffers()
    {
        while (ob_get_level() > 0) {
            @ob_end_clean();
        }
    }

    /**
     * 导入：接受粘贴 JSON 或上传 .json 文件。
     * merge_mode=merge 时追加候选到 merge_into 指定的已有快照。
     */
    protected function importAction()
    {
        $json = trim((string)$this->request->get('json', ''));
        if ($json === ''
            && isset($_FILES['file'])
            && is_array($_FILES['file'])
            && isset($_FILES['file']['error'])
            && (int)$_FILES['file']['error'] === UPLOAD_ERR_OK
            && is_uploaded_file($_FILES['file']['tmp_name'])) {
            $json = trim((string)@file_get_contents($_FILES['file']['tmp_name']));
        }

        if ($json === '') {
            $this->notify('导入失败：未提供 JSON 内容', 'error');
            $this->redirect();
        }

        $data = json_decode($json, true);
        if (!Plugin::validSnapshot($data)) {
            $this->notify('导入失败：JSON 不是合法的对照快照（需含 id 与 candidates）。', 'error');
            $this->redirect();
        }

        $data = Plugin::normalizeSnapshot($data);
        $mergeMode = trim((string)$this->request->get('merge_mode', 'new'));
        if ($mergeMode === 'merge') {
            $this->mergeImportAction($data);
            return;
        }

        $id = $data['id'];

        $orig = Plugin::runPath($id . '.original');
        if (!is_file($orig)) {
            @file_put_contents($orig, self::encode($data));
        }
        $ok = @file_put_contents(Plugin::runPath($id), self::encode($data)) !== false;
        if (!$ok) {
            $this->notify('导入失败：写入 data 目录失败，请检查目录权限。', 'error');
            $this->redirect();
        }

        $this->notify('已导入快照 ' . $id, 'success');
        $this->redirect();
    }

    /**
     * 增量合并：把 incoming 候选追加到目标快照。
     */
    protected function mergeImportAction($incoming)
    {
        $targetId = preg_replace('/[^0-9a-zA-Z_-]/', '', (string)$this->request->get('merge_into', ''));
        if ($targetId === '') {
            $this->notify('合并失败：请选择目标快照。', 'error');
            $this->redirect();
        }
        $path = Plugin::runPath($targetId);
        if (!is_file($path)) {
            $this->notify('合并失败：目标快照「' . $targetId . '」不存在。', 'error');
            $this->redirect();
        }

        $base = json_decode((string)@file_get_contents($path), true);
        if (!is_array($base) || empty($base['candidates'])) {
            $this->notify('合并失败：目标快照无法解析。', 'error');
            $this->redirect();
        }

        // 首次合并前若无 original 备份，先备份当前目标
        $orig = Plugin::runPath($targetId . '.original');
        if (!is_file($orig)) {
            @file_put_contents($orig, self::encode(Plugin::normalizeSnapshot($base)));
        }

        $result = Plugin::mergeSnapshots($base, $incoming);
        $merged = $result['base'];
        $added = (int)$result['added'];
        // 保持目标 id
        $merged['id'] = $targetId;

        $ok = @file_put_contents($path, self::encode($merged)) !== false;
        if (!$ok) {
            $this->notify('合并失败：写入 data 目录失败，请检查目录权限。', 'error');
            $this->redirect();
        }

        $total = isset($merged['candidates']) && is_array($merged['candidates'])
            ? count($merged['candidates'])
            : 0;
        $this->notify(
            '已合并 ' . $added . ' 个候选到 ' . $targetId . '，现共 ' . $total . ' 个',
            'success'
        );
        $this->redirect();
    }

    /**
     * 保存编辑：覆盖 prompt/verdict/auditor/mode/chapter_no、候选文本与分数、排名。
     */
    protected function saveAction()
    {
        $id = $this->safeId();
        $path = Plugin::runPath($id);
        if ($id === '' || !is_file($path)) {
            $this->notify('保存失败：快照不存在。', 'error');
            $this->redirect();
        }

        $data = json_decode((string)@file_get_contents($path), true);
        if (!is_array($data)) {
            $this->notify('保存失败：快照解析失败。', 'error');
            $this->redirect();
        }

        $data['prompt'] = trim((string)$this->request->get('prompt', ''));
        $data['verdict'] = trim((string)$this->request->get('verdict', ''));
        $data['auditor'] = trim((string)$this->request->get('auditor', ''));
        $data['mode'] = trim((string)$this->request->get('mode', ''));

        $chapterNo = (int)$this->request->get('chapter_no', 0);
        $data['chapter_no'] = $chapterNo >= 1 ? $chapterNo : null;

        // 候选内容（按候选 index 定位）
        $idxList = $this->request->get('cand_index', array());
        if (is_array($idxList)) {
            foreach ($idxList as $idxRaw) {
                $target = (int)$idxRaw;
                $pos = $this->findCandidatePos($data, $target);
                if ($pos === null) {
                    continue;
                }
                $c = &$data['candidates'][$pos];
                $c['text'] = (string)$this->request->get('cand_text_' . $target, $c['text']);
                $c['comment'] = (string)$this->request->get('cand_comment_' . $target, $c['comment']);
                $overall = (float)$this->request->get('cand_overall_' . $target, 0);
                $c['score'] = is_array($c['score']) ? $c['score'] : array();
                $c['score']['overall'] = $overall;
                $c['score']['scores'] = self::parseScores((string)$this->request->get('cand_scores_' . $target, ''));
                $c['score']['comment'] = $c['comment'];
                $c['score']['strengths'] = self::parseLines((string)$this->request->get('cand_strengths_' . $target, ''));
                $c['score']['weaknesses'] = self::parseLines((string)$this->request->get('cand_weaknesses_' . $target, ''));
                unset($c);
            }
        }

        // 排名
        $rankIdx = $this->request->get('rank_index', array());
        $rankNo = $this->request->get('rank_no', array());
        if (is_array($rankIdx) && is_array($rankNo)) {
            $pairs = array();
            $n = min(count($rankIdx), count($rankNo));
            for ($k = 0; $k < $n; $k++) {
                $pairs[] = array((int)$rankNo[$k], (int)$rankIdx[$k]);
            }
            usort($pairs, function ($a, $b) {
                if ($a[0] < $b[0]) {
                    return -1;
                }
                if ($a[0] > $b[0]) {
                    return 1;
                }
                return 0;
            });
            $ranking = array();
            foreach ($pairs as $p) {
                $ranking[] = $p[1];
            }
            if ($ranking) {
                $data['ranking'] = $ranking;
                $data['best_index'] = $ranking[0];
            }
        }

        $ok = @file_put_contents($path, self::encode(Plugin::normalizeSnapshot($data))) !== false;
        if (!$ok) {
            $this->notify('保存失败：写入失败，请检查目录权限。', 'error');
            $this->redirect();
        }

        $this->notify('已保存快照 ' . $id, 'success');
        $this->redirect('&id=' . urlencode($id));
    }

    /**
     * 删除：移入 data/.trash。
     */
    protected function deleteAction()
    {
        $id = $this->safeId();
        $path = Plugin::runPath($id);
        if ($id === '' || !is_file($path)) {
            $this->notify('删除失败：快照不存在。', 'error');
            $this->redirect();
        }
        $dir = Plugin::trashDir();
        if (!is_dir($dir)) {
            @mkdir($dir, 0755, true);
        }
        if (@rename($path, $dir . '/' . $id . '.json')) {
            Votes::delete($id);
            $this->notify('已删除快照 ' . $id . '（可到 data/.trash 找回）', 'success');
        } else {
            $this->notify('删除失败：无法移动文件。', 'error');
        }
        $this->redirect();
    }

    /**
     * 删除单个候选：从快照移除并同步更新 ranking / best_index，清理其读者投票。
     * 立即生效（不经「保存」），删除后留在编辑页。
     */
    protected function deleteCandidateAction()
    {
        $id = $this->safeId();
        $path = Plugin::runPath($id);
        if ($id === '' || !is_file($path)) {
            $this->notify('删除候选失败：快照不存在。', 'error');
            $this->redirect();
        }

        $cand = (int)$this->request->get('cand', -1);
        if ($cand < 0) {
            $this->notify('删除候选失败：缺少候选 index。', 'error');
            $this->redirect('&id=' . urlencode($id));
        }

        $data = json_decode((string)@file_get_contents($path), true);
        if (!is_array($data) || empty($data['candidates']) || !is_array($data['candidates'])) {
            $this->notify('删除候选失败：快照解析失败。', 'error');
            $this->redirect('&id=' . urlencode($id));
        }

        $pos = $this->findCandidatePos($data, $cand);
        if ($pos === null) {
            $this->notify('删除候选失败：候选不存在。', 'error');
            $this->redirect('&id=' . urlencode($id));
        }
        if (count($data['candidates']) <= 1) {
            $this->notify('删除候选失败：至少需保留一个候选。', 'error');
            $this->redirect('&id=' . urlencode($id));
        }

        array_splice($data['candidates'], $pos, 1);

        // 排名中剔除该 index
        if (isset($data['ranking']) && is_array($data['ranking'])) {
            $data['ranking'] = array_values(array_filter(
                $data['ranking'],
                function ($idx) use ($cand) {
                    return (int)$idx !== $cand;
                }
            ));
        }
        // 删除的若是最佳，则清空 best_index
        if (isset($data['best_index']) && (int)$data['best_index'] === $cand) {
            $data['best_index'] = null;
        }

        $ok = @file_put_contents($path, self::encode(Plugin::normalizeSnapshot($data))) !== false;
        if (!$ok) {
            $this->notify('删除候选失败：写入失败，请检查目录权限。', 'error');
            $this->redirect('&id=' . urlencode($id));
        }

        Votes::deleteCandidate($id, $cand);

        $this->notify('已删除候选 ' . $cand . '（读者投票已同步清理）', 'success');
        $this->redirect('&id=' . urlencode($id));
    }

    /**
     * 还原：用导入时的原始备份覆盖当前数据。
     */
    protected function restoreAction()
    {
        $id = $this->safeId();
        $orig = Plugin::runPath($id . '.original');
        if ($id === '' || !is_file($orig)) {
            $this->notify('还原失败：无原始备份。', 'error');
            $this->redirect();
        }
        if (@copy($orig, Plugin::runPath($id))) {
            $this->notify('已还原快照 ' . $id, 'success');
        } else {
            $this->notify('还原失败：写入失败。', 'error');
        }
        $this->redirect();
    }

    /**
     * 导出：下载当前快照 JSON。
     */
    protected function exportAction()
    {
        $id = $this->safeId();
        $path = Plugin::runPath($id);
        if ($id === '' || !is_file($path)) {
            $this->notify('导出失败：快照不存在。', 'error');
            $this->redirect();
        }
        $data = json_decode((string)@file_get_contents($path), true);
        header('Content-Type: application/json; charset=utf-8');
        header('Content-Disposition: attachment; filename="compare-' . $id . '.json"');
        echo self::encode(is_array($data) ? $data : array());
        exit;
    }

    protected function safeId()
    {
        return preg_replace('/[^0-9a-zA-Z_-]/', '', (string)$this->request->get('id', ''));
    }

    protected function findCandidatePos($data, $target)
    {
        if (!isset($data['candidates']) || !is_array($data['candidates'])) {
            return null;
        }
        foreach ($data['candidates'] as $k => $c) {
            if (isset($c['index']) && (int)$c['index'] === $target) {
                return $k;
            }
        }
        return null;
    }

    /**
     * 解析「维度名=分数」多行文本为 scores 关联数组。
     */
    protected static function parseScores($text)
    {
        $scores = array();
        foreach (preg_split('/[\r\n]+/', $text) as $line) {
            $line = trim($line);
            if ($line === '') {
                continue;
            }
            $pos = strpos($line, '=');
            if ($pos === false) {
                continue;
            }
            $k = trim(substr($line, 0, $pos));
            $v = trim(substr($line, $pos + 1));
            if ($k === '' || $v === '') {
                continue;
            }
            if (is_numeric($v)) {
                $scores[$k] = (float)$v;
            } else {
                $scores[$k] = $v;
            }
        }
        return $scores;
    }

    /**
     * 多行文本 → 字符串数组（strengths/weaknesses）。
     */
    protected static function parseLines($text)
    {
        $out = array();
        foreach (preg_split('/[\r\n]+/', $text) as $line) {
            $line = trim($line);
            if ($line !== '') {
                $out[] = $line;
            }
        }
        return $out;
    }

    protected static function encode($data)
    {
        return json_encode($data, JSON_UNESCAPED_UNICODE | JSON_PRETTY_PRINT);
    }

    protected function notify($msg, $type = 'notice')
    {
        try {
            \Typecho\Widget::widget('Widget_Notice')->set($msg, $type);
        } catch (\Exception $e) {
            // 消息展示失败不影响流程
        }
    }

    protected function redirect($extra = '')
    {
        $this->response->redirect(\Helper::url('XujingCompare/Panel.php') . $extra);
    }
}
