<?php
namespace TypechoPlugin\XujingCompare;

if (!defined('__TYPECHO_ROOT_DIR__')) {
    exit;
}

/**
 * 读者投票存储：与快照分离，data/votes/{runId}.json
 * 仅总分 0.0–10.0；公开均分（主）+ 票数（次）；Cookie+指纹防刷。
 */
class Votes
{
    const COOKIE_VID = 'xujing_cmp_vid';
    const RATE_SECONDS = 60;
    const SCORE_MIN = 0.0;
    const SCORE_MAX = 10.0;

    public static function votesDir()
    {
        $dir = Plugin::dataDir() . DIRECTORY_SEPARATOR . 'votes';
        self::ensureDir($dir);
        return $dir;
    }

    public static function votesPath($runId)
    {
        $runId = self::safeId($runId);
        return self::votesDir() . DIRECTORY_SEPARATOR . $runId . '.json';
    }

    /**
     * 确保目录存在且尽量可写；失败返回 false。
     */
    public static function ensureDir($dir)
    {
        $dir = rtrim(str_replace(array('/', '\\'), DIRECTORY_SEPARATOR, (string)$dir), DIRECTORY_SEPARATOR);
        if ($dir === '') {
            return false;
        }
        if (!is_dir($dir)) {
            // 先建父目录 data/
            $parent = dirname($dir);
            if ($parent !== '' && $parent !== '.' && !is_dir($parent)) {
                @mkdir($parent, 0775, true);
            }
            if (!@mkdir($dir, 0775, true) && !is_dir($dir)) {
                return false;
            }
        }
        // 尝试放宽权限（共享主机常需 0775/0777）
        if (!is_writable($dir)) {
            @chmod($dir, 0775);
            clearstatcache(true, $dir);
        }
        if (!is_writable($dir)) {
            @chmod($dir, 0777);
            clearstatcache(true, $dir);
        }
        // 放置空 index，避免目录列表
        $index = $dir . DIRECTORY_SEPARATOR . 'index.html';
        if (!is_file($index)) {
            @file_put_contents($index, '');
        }
        return is_dir($dir) && is_writable($dir);
    }

    /**
     * 打开投票文件（读写+锁）。失败返回 array(error=>…)。
     * @return resource|array
     */
    protected static function openVoteFile($path)
    {
        $dir = dirname($path);
        if (!self::ensureDir($dir)) {
            return array(
                'error' => '投票目录不可写，请将插件 data/votes 设为 775/777 可写',
            );
        }

        // 文件不存在时先用 file_put_contents 建空结构（比 fopen c+ 兼容性更好）
        if (!is_file($path)) {
            $seed = json_encode(self::emptyStore(basename($path, '.json')), JSON_UNESCAPED_UNICODE);
            $wrote = @file_put_contents($path, $seed !== false ? $seed : '{}');
            if ($wrote === false) {
                @chmod($dir, 0777);
                clearstatcache(true, $dir);
                $wrote = @file_put_contents($path, $seed !== false ? $seed : '{}');
            }
            if ($wrote === false) {
                return array(
                    'error' => '无法创建投票文件，请检查 data/votes 写权限',
                );
            }
            @chmod($path, 0666);
        }

        if (!is_readable($path) || !is_writable($path)) {
            @chmod($path, 0666);
            clearstatcache(true, $path);
        }

        $fh = @fopen($path, 'c+');
        if ($fh === false) {
            $fh = @fopen($path, 'r+');
        }
        if ($fh === false) {
            $fh = @fopen($path, 'a+');
            if ($fh !== false) {
                // a+ 指针在末尾，后续 rewind
            }
        }
        if ($fh === false) {
            $hint = '';
            if (!is_writable($path)) {
                $hint = '（文件只读）';
            } elseif (!is_writable($dir)) {
                $hint = '（目录不可写）';
            }
            return array(
                'error' => '无法打开投票文件' . $hint . '，请 chmod 777 插件 data 与 data/votes',
            );
        }
        return $fh;
    }

    public static function safeId($id)
    {
        return preg_replace('/[^0-9a-zA-Z_-]/', '', (string)$id);
    }

    /**
     * 规范化分数到 [0,10] 一位小数。
     */
    public static function clampScore($score)
    {
        $f = round((float)$score, 1);
        if ($f < self::SCORE_MIN) {
            $f = self::SCORE_MIN;
        }
        if ($f > self::SCORE_MAX) {
            $f = self::SCORE_MAX;
        }
        return $f;
    }

    /**
     * 空投票结构。
     */
    public static function emptyStore($runId)
    {
        return array(
            'run_id' => self::safeId($runId),
            'updated_at' => 0,
            'candidates' => array(),
            'ballots' => array(),
        );
    }

    /**
     * 只读加载（无锁）。
     */
    public static function load($runId)
    {
        $runId = self::safeId($runId);
        if ($runId === '') {
            return self::emptyStore('');
        }
        $path = self::votesPath($runId);
        if (!is_file($path)) {
            return self::emptyStore($runId);
        }
        $raw = @file_get_contents($path);
        $data = $raw ? json_decode($raw, true) : null;
        if (!is_array($data)) {
            return self::emptyStore($runId);
        }
        return self::normalizeStore($data, $runId);
    }

    public static function normalizeStore($data, $runId)
    {
        $out = self::emptyStore($runId);
        if (isset($data['updated_at'])) {
            $out['updated_at'] = (int)$data['updated_at'];
        }
        if (!empty($data['candidates']) && is_array($data['candidates'])) {
            foreach ($data['candidates'] as $k => $v) {
                if (!is_array($v)) {
                    continue;
                }
                $key = (string)$k;
                $sum = isset($v['sum']) ? (float)$v['sum'] : 0.0;
                $count = isset($v['count']) ? (int)$v['count'] : 0;
                if ($count < 0) {
                    $count = 0;
                }
                $avg = $count > 0
                    ? round($sum / $count, 1)
                    : (isset($v['avg']) ? round((float)$v['avg'], 1) : 0.0);
                $out['candidates'][$key] = array(
                    'sum' => $sum,
                    'count' => $count,
                    'avg' => $avg,
                );
            }
        }
        if (!empty($data['ballots']) && is_array($data['ballots'])) {
            $out['ballots'] = $data['ballots'];
        }
        return $out;
    }

    /**
     * 候选汇总：index => {avg, count}（缺省 count=0）
     */
    public static function summaryFor($runId, $candidateIndexes = null)
    {
        $store = self::load($runId);
        $out = array();
        $keys = array();
        if (is_array($candidateIndexes)) {
            foreach ($candidateIndexes as $idx) {
                $keys[] = (string)(int)$idx;
            }
        } else {
            $keys = array_keys($store['candidates']);
        }
        foreach ($keys as $key) {
            if (isset($store['candidates'][$key])) {
                $c = $store['candidates'][$key];
                $out[$key] = array(
                    'avg' => (float)$c['avg'],
                    'count' => (int)$c['count'],
                );
            } else {
                $out[$key] = array('avg' => 0.0, 'count' => 0);
            }
        }
        return $out;
    }

    /**
     * 均分降序 ranking：[{index, avg, count}, ...]
     */
    public static function rankingFromSummary($summary)
    {
        $rows = array();
        foreach ($summary as $idx => $s) {
            $rows[] = array(
                'index' => (int)$idx,
                'avg' => isset($s['avg']) ? (float)$s['avg'] : 0.0,
                'count' => isset($s['count']) ? (int)$s['count'] : 0,
            );
        }
        usort($rows, function ($a, $b) {
            if ($a['avg'] > $b['avg']) {
                return -1;
            }
            if ($a['avg'] < $b['avg']) {
                return 1;
            }
            if ($a['count'] > $b['count']) {
                return -1;
            }
            if ($a['count'] < $b['count']) {
                return 1;
            }
            if ($a['index'] < $b['index']) {
                return -1;
            }
            if ($a['index'] > $b['index']) {
                return 1;
            }
            return 0;
        });
        return $rows;
    }

    /**
     * 访客 vid：读 Cookie，无则生成并 Set-Cookie。
     */
    public static function ensureVisitorId()
    {
        $vid = '';
        if (isset($_COOKIE[self::COOKIE_VID])) {
            $vid = preg_replace('/[^0-9a-zA-Z_-]/', '', (string)$_COOKIE[self::COOKIE_VID]);
        }
        if ($vid === '' || strlen($vid) < 8) {
            try {
                $vid = 'v_' . bin2hex(random_bytes(8));
            } catch (\Exception $e) {
                $vid = 'v_' . substr(md5(uniqid((string)mt_rand(), true)), 0, 16);
            }
            $expire = time() + 86400 * 400;
            // PHP 7.2 兼容：不用 options 数组
            @setcookie(self::COOKIE_VID, $vid, $expire, '/');
            $_COOKIE[self::COOKIE_VID] = $vid;
        }
        return $vid;
    }

    public static function clientIp()
    {
        if (!empty($_SERVER['HTTP_X_FORWARDED_FOR'])) {
            $parts = explode(',', (string)$_SERVER['HTTP_X_FORWARDED_FOR']);
            $ip = trim($parts[0]);
            if ($ip !== '') {
                return $ip;
            }
        }
        if (!empty($_SERVER['REMOTE_ADDR'])) {
            return (string)$_SERVER['REMOTE_ADDR'];
        }
        return '0.0.0.0';
    }

    public static function voteSalt()
    {
        static $salt = null;
        if ($salt !== null) {
            return $salt;
        }
        $salt = 'xujing-cmp-default-salt';
        try {
            $options = \Typecho\Widget::widget('Widget_Options');
            $p = $options->plugin('XujingCompare');
            if (isset($p->vote_salt) && is_string($p->vote_salt) && $p->vote_salt !== '') {
                $salt = $p->vote_salt;
            }
        } catch (\Exception $e) {
            // 默认 salt
        }
        return $salt;
    }

    /**
     * 站点密钥（优先 Typecho secret + 插件 salt），用于公开投票签名。
     * 不用 Typecho CSRF：其 protect() 失败会 goBack() 成 HTML 200，前台无法解析。
     */
    public static function siteSecret()
    {
        $secret = self::voteSalt();
        try {
            $options = \Typecho\Widget::widget('Widget_Options');
            if (isset($options->secret) && is_string($options->secret) && $options->secret !== '') {
                $secret = $options->secret . '|' . self::voteSalt();
            }
        } catch (\Exception $e) {
            // keep salt
        }
        return $secret;
    }

    /**
     * 生成某快照的投票 token（按 UTC 日滚动，前后日均有效）。
     */
    public static function makeVoteToken($runId)
    {
        return self::tokenForDay(self::safeId($runId), gmdate('Y-m-d'));
    }

    /**
     * 校验投票 token。
     */
    public static function verifyVoteToken($runId, $token)
    {
        $runId = self::safeId($runId);
        $token = trim((string)$token);
        if ($runId === '' || $token === '') {
            return false;
        }
        $days = array(
            gmdate('Y-m-d'),
            gmdate('Y-m-d', time() - 86400),
            gmdate('Y-m-d', time() + 86400),
        );
        foreach ($days as $day) {
            $expect = self::tokenForDay($runId, $day);
            if ($expect !== '' && self::hashEquals($expect, $token)) {
                return true;
            }
        }
        return false;
    }

    protected static function tokenForDay($runId, $day)
    {
        $raw = hash_hmac('sha256', 'xujing-cmp-vote|' . $runId . '|' . $day, self::siteSecret());
        // 截短便于 URL/表单；仍有 128 bit
        return substr($raw, 0, 32);
    }

    protected static function hashEquals($a, $b)
    {
        if (function_exists('hash_equals')) {
            return hash_equals($a, $b);
        }
        if (!is_string($a) || !is_string($b) || strlen($a) !== strlen($b)) {
            return false;
        }
        $r = 0;
        $len = strlen($a);
        for ($i = 0; $i < $len; $i++) {
            $r |= ord($a[$i]) ^ ord($b[$i]);
        }
        return $r === 0;
    }

    public static function fingerprint($vid)
    {
        $ip = self::clientIp();
        $ua = isset($_SERVER['HTTP_USER_AGENT']) ? substr((string)$_SERVER['HTTP_USER_AGENT'], 0, 80) : '';
        return hash('sha256', $vid . '|' . $ip . '|' . $ua . '|' . self::voteSalt());
    }

    public static function ipHash()
    {
        return hash('sha256', self::clientIp() . '|' . self::voteSalt());
    }

    /**
     * 当前访客在该 run 上的各候选分数。
     *
     * @return array<string,float>
     */
    public static function myScores($runId, $vid = null)
    {
        if ($vid === null) {
            $vid = self::ensureVisitorId();
        }
        $store = self::load($runId);
        $bid = self::ballotKey($vid);
        if (!isset($store['ballots'][$bid]['scores']) || !is_array($store['ballots'][$bid]['scores'])) {
            return array();
        }
        $out = array();
        foreach ($store['ballots'][$bid]['scores'] as $k => $v) {
            $out[(string)$k] = self::clampScore($v);
        }
        return $out;
    }

    public static function ballotKey($vid)
    {
        return substr(hash('sha256', 'ballot|' . $vid . '|' . self::voteSalt()), 0, 24);
    }

    /**
     * 提交/改分。成功返回 array；失败返回 array(error=>msg)。
     *
     * @param int[] $validIndexes 合法候选 index
     */
    public static function cast($runId, $candIndex, $score, $validIndexes)
    {
        $runId = self::safeId($runId);
        if ($runId === '') {
            return array('error' => '无效快照 id');
        }
        $candKey = (string)(int)$candIndex;
        $valid = array();
        foreach ($validIndexes as $i) {
            $valid[(string)(int)$i] = true;
        }
        if (!isset($valid[$candKey])) {
            return array('error' => '无效候选');
        }
        $score = self::clampScore($score);
        $vid = self::ensureVisitorId();
        $fp = self::fingerprint($vid);
        $bid = self::ballotKey($vid);
        $now = time();

        $path = self::votesPath($runId);
        $opened = self::openVoteFile($path);
        if (is_array($opened)) {
            return $opened;
        }
        $fh = $opened;
        if (!@flock($fh, LOCK_EX)) {
            // 部分主机 flock 不可用：降级继续写（小站可接受）
            // 不直接失败
        }

        $result = null;
        try {
            rewind($fh);
            $raw = stream_get_contents($fh);
            $data = ($raw !== false && $raw !== '') ? json_decode($raw, true) : null;
            $store = is_array($data) ? self::normalizeStore($data, $runId) : self::emptyStore($runId);

            // 限频：同一 ballot 60s 内不可连投
            if (isset($store['ballots'][$bid]['updated_at'])) {
                $last = (int)$store['ballots'][$bid]['updated_at'];
                if ($last > 0 && ($now - $last) < self::RATE_SECONDS) {
                    $result = array(
                        'error' => '投票过快，请 ' . (self::RATE_SECONDS - ($now - $last)) . ' 秒后再试',
                    );
                }
            }

            if ($result === null) {
                if (!isset($store['candidates'][$candKey])) {
                    $store['candidates'][$candKey] = array('sum' => 0.0, 'count' => 0, 'avg' => 0.0);
                }
                $agg = $store['candidates'][$candKey];
                $sum = (float)$agg['sum'];
                $count = (int)$agg['count'];

                if (!isset($store['ballots'][$bid]) || !is_array($store['ballots'][$bid])) {
                    $store['ballots'][$bid] = array(
                        'fp' => $fp,
                        'ip_hash' => self::ipHash(),
                        'scores' => array(),
                        'updated_at' => 0,
                    );
                }
                $store['ballots'][$bid]['fp'] = $fp;
                $store['ballots'][$bid]['ip_hash'] = self::ipHash();
                if (!isset($store['ballots'][$bid]['scores']) || !is_array($store['ballots'][$bid]['scores'])) {
                    $store['ballots'][$bid]['scores'] = array();
                }

                $old = null;
                if (isset($store['ballots'][$bid]['scores'][$candKey])) {
                    $old = self::clampScore($store['ballots'][$bid]['scores'][$candKey]);
                }

                if ($old === null) {
                    $sum += $score;
                    $count += 1;
                } else {
                    $sum = $sum - $old + $score;
                }
                if ($count < 0) {
                    $count = 0;
                }
                if ($sum < 0) {
                    $sum = 0.0;
                }
                $avg = $count > 0 ? round($sum / $count, 1) : 0.0;
                $store['candidates'][$candKey] = array(
                    'sum' => $sum,
                    'count' => $count,
                    'avg' => $avg,
                );
                $store['ballots'][$bid]['scores'][$candKey] = $score;
                $store['ballots'][$bid]['updated_at'] = $now;
                $store['updated_at'] = $now;
                $store['run_id'] = $runId;

                $json = json_encode($store, JSON_UNESCAPED_UNICODE | JSON_PRETTY_PRINT);
                ftruncate($fh, 0);
                rewind($fh);
                fwrite($fh, $json);
                fflush($fh);

                $summary = self::summaryForRunStore($store, array_keys($valid));
                $result = array(
                    'ok' => true,
                    'index' => (int)$candKey,
                    'avg' => $avg,
                    'count' => $count,
                    'my_score' => $score,
                    'summary' => $summary,
                    'ranking' => self::rankingFromSummary($summary),
                );
            }
        } finally {
            flock($fh, LOCK_UN);
            fclose($fh);
        }
        return $result !== null ? $result : array('error' => '投票失败');
    }

    protected static function summaryForRunStore($store, $keys)
    {
        $out = array();
        foreach ($keys as $k) {
            $key = (string)$k;
            if (isset($store['candidates'][$key])) {
                $c = $store['candidates'][$key];
                $out[$key] = array(
                    'avg' => (float)$c['avg'],
                    'count' => (int)$c['count'],
                );
            } else {
                $out[$key] = array('avg' => 0.0, 'count' => 0);
            }
        }
        return $out;
    }

    /**
     * 删除投票文件。
     */
    public static function delete($runId)
    {
        $path = self::votesPath($runId);
        if (is_file($path)) {
            @unlink($path);
        }
    }

    /**
     * 删除单候选的投票：移除候选汇总，并从所有 ballot 的 scores 中剔除该候选。
     * 无投票文件时直接返回 true。
     */
    public static function deleteCandidate($runId, $candIndex)
    {
        $runId = self::safeId($runId);
        if ($runId === '' || !is_file(self::votesPath($runId))) {
            return true;
        }
        $candKey = (string)(int)$candIndex;

        $path = self::votesPath($runId);
        $opened = self::openVoteFile($path);
        if (is_array($opened)) {
            return false;
        }
        $fh = $opened;
        if (!@flock($fh, LOCK_EX)) {
            // 部分主机 flock 不可用：降级继续写（小站可接受）
        }

        try {
            rewind($fh);
            $raw = stream_get_contents($fh);
            $data = ($raw !== false && $raw !== '') ? json_decode($raw, true) : null;
            $store = is_array($data) ? self::normalizeStore($data, $runId) : self::emptyStore($runId);

            $changed = false;
            if (isset($store['candidates'][$candKey])) {
                unset($store['candidates'][$candKey]);
                $changed = true;
            }
            foreach ($store['ballots'] as $bid => &$ballot) {
                if (is_array($ballot)
                    && isset($ballot['scores'])
                    && is_array($ballot['scores'])
                    && array_key_exists($candKey, $ballot['scores'])) {
                    unset($ballot['scores'][$candKey]);
                    $changed = true;
                }
            }
            unset($ballot);

            if ($changed) {
                $store['updated_at'] = time();
                $json = json_encode($store, JSON_UNESCAPED_UNICODE | JSON_PRETTY_PRINT);
                ftruncate($fh, 0);
                rewind($fh);
                fwrite($fh, $json);
                fflush($fh);
            }
        } finally {
            flock($fh, LOCK_UN);
            fclose($fh);
        }
        return true;
    }

    /**
     * 清空投票（保留空文件结构）。
     */
    public static function clear($runId)
    {
        $runId = self::safeId($runId);
        if ($runId === '') {
            return false;
        }
        if (!self::ensureDir(self::votesDir())) {
            return false;
        }
        $store = self::emptyStore($runId);
        $store['updated_at'] = time();
        $path = self::votesPath($runId);
        $ok = @file_put_contents(
            $path,
            json_encode($store, JSON_UNESCAPED_UNICODE | JSON_PRETTY_PRINT)
        ) !== false;
        if ($ok) {
            @chmod($path, 0666);
        }
        return $ok;
    }

    /**
     * 列表摘要：最高均分文案。
     */
    public static function listSummaryText($runId)
    {
        $store = self::load($runId);
        if (empty($store['candidates'])) {
            return '—';
        }
        $bestAvg = null;
        $totalVotes = 0;
        foreach ($store['candidates'] as $c) {
            $totalVotes += (int)$c['count'];
            if ($bestAvg === null || (float)$c['avg'] > $bestAvg) {
                $bestAvg = (float)$c['avg'];
            }
        }
        if ($totalVotes <= 0 || $bestAvg === null) {
            return '—';
        }
        return '读者均分 ' . rtrim(rtrim(number_format($bestAvg, 1), '0'), '.') . '（' . $totalVotes . '票）';
    }
}
