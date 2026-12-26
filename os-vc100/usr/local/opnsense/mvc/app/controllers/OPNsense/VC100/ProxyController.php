<?php

namespace OPNsense\VC100;

use OPNsense\Base\IndexController as BaseIndexController;
use OPNsense\Mvc\Dispatcher;

class ProxyController extends BaseIndexController
{
    public function beforeExecuteRoute(Dispatcher $dispatcher)
    {
        if (!$dispatcher->wasForwarded()) {
            if (!$this->doAuth()) {
                return false;
            }
            $action = $dispatcher->getActionName();
            $method = strtoupper($_SERVER['REQUEST_METHOD'] ?? 'GET');
            if ($action === 'api' && !in_array($method, ['GET', 'HEAD', 'OPTIONS'], true)) {
                $expected = (string)$this->session->get('$PHALCON/CSRF$');
                $got = (string)($_SERVER['HTTP_X_OPN_CSRF'] ?? '');
                if ($expected === '' || !hash_equals($expected, $got)) {
                    $this->response->setStatusCode(403, 'Forbidden');
                    return false;
                }
            }
        }
        $this->logged_in_user = $this->session->get('Username');
        return true;
    }

    public function appAction()
    {
        $csrf = (string)$this->session->get('$PHALCON/CSRF$');
        if ($csrf === '') {
            $csrf = (string)$this->security->getToken();
        }
        session_write_close();
        $this->view->disable();
        $ch = curl_init('http://127.0.0.1:36435/app');
        curl_setopt_array($ch, [
            CURLOPT_RETURNTRANSFER => true,
            CURLOPT_TIMEOUT => 5,
            CURLOPT_HTTPHEADER => ['X-OPN-CSRF: ' . $csrf],
        ]);
        $html = curl_exec($ch);
        $code = curl_getinfo($ch, CURLINFO_HTTP_CODE);
        curl_close($ch);

        http_response_code($code ?: 502);
        header('Content-Type: text/html; charset=utf-8');
        header('Cache-Control: no-cache');
        echo $html !== false ? $html : '<h3>VC100 Rust 引擎未就绪</h3>';
    }

    public function assetsAction($file = '')
    {
        session_write_close();
        $this->view->disable();
        $name = isset($_GET['f']) && $_GET['f'] !== '' ? (string)$_GET['f'] : (string)$file;
        $safe = basename($name);
        if ($safe === '') {
            http_response_code(404);
            return;
        }
        $ch = curl_init('http://127.0.0.1:36435/assets/' . rawurlencode($safe));
        curl_setopt_array($ch, [
            CURLOPT_RETURNTRANSFER => true,
            CURLOPT_HEADER => true,
            CURLOPT_TIMEOUT => 10,
            CURLOPT_ENCODING => '',
        ]);
        $raw = curl_exec($ch);
        $code = curl_getinfo($ch, CURLINFO_HTTP_CODE);
        $hdrSize = curl_getinfo($ch, CURLINFO_HEADER_SIZE);
        curl_close($ch);

        if ($raw === false) {
            http_response_code(502);
            return;
        }
        http_response_code($code);
        foreach (explode("\r\n", substr($raw, 0, $hdrSize)) as $line) {
            if (stripos($line, 'Content-Type:') === 0 ||
                stripos($line, 'Cache-Control:') === 0 ||
                stripos($line, 'ETag:') === 0) {
                header($line);
            }
        }
        echo substr($raw, $hdrSize);
    }

    public function apiAction()
    {
        session_write_close();
        $this->view->disable();
        $segments = func_get_args();
        $path = '/api/' . implode('/', $segments);
        $qs = isset($_SERVER['QUERY_STRING']) && $_SERVER['QUERY_STRING'] !== '' ? ('?' . $_SERVER['QUERY_STRING']) : '';
        $targetUrl = 'http://127.0.0.1:36435' . $path . $qs;
        $method = $_SERVER['REQUEST_METHOD'] ?? 'GET';

        $headers = [];
        if (!empty($_SERVER['CONTENT_TYPE'])) {
            $headers[] = 'Content-Type: ' . $_SERVER['CONTENT_TYPE'];
        }
        if (!empty($_SERVER['HTTP_ACCEPT'])) {
            $headers[] = 'Accept: ' . $_SERVER['HTTP_ACCEPT'];
        }
        if (!empty($_SERVER['HTTP_CONFIG_REVISION'])) {
            $headers[] = 'Config-Revision: ' . $_SERVER['HTTP_CONFIG_REVISION'];
        }
        if (!empty($_SERVER['HTTP_IDEMPOTENCY_KEY'])) {
            $headers[] = 'Idempotency-Key: ' . $_SERVER['HTTP_IDEMPOTENCY_KEY'];
        }

        $isSse = (strpos($path, '/events/stream') !== false) ||
                 (isset($_SERVER['HTTP_ACCEPT']) && stripos($_SERVER['HTTP_ACCEPT'], 'text/event-stream') !== false);
        if ($isSse) {
            @set_time_limit(55);
            while (ob_get_level() > 0) {
                @ob_end_flush();
            }
            header('Content-Type: text/event-stream; charset=utf-8');
            header('Cache-Control: no-cache');
            header('X-Accel-Buffering: no');
            $ch = curl_init($targetUrl);
            curl_setopt_array($ch, [
                CURLOPT_HTTPHEADER => $headers,
                CURLOPT_RETURNTRANSFER => false,
                CURLOPT_HEADER => false,
                CURLOPT_CONNECTTIMEOUT => 2,
                CURLOPT_TIMEOUT => 50,
                CURLOPT_WRITEFUNCTION => function ($ch, $chunk) {
                    echo $chunk;
                    @flush();
                    return connection_aborted() ? 0 : strlen($chunk);
                },
            ]);
            curl_exec($ch);
            curl_close($ch);
            return;
        }

        @set_time_limit(130);
        $headers[] = 'Expect:';
        $body = file_get_contents('php://input');
        if (($body === false || $body === '') &&
            !empty($_FILES['file']['tmp_name']) &&
            is_uploaded_file($_FILES['file']['tmp_name'])) {
            $body = file_get_contents($_FILES['file']['tmp_name']);
            $headers = array_values(array_filter($headers, function ($h) {
                return stripos($h, 'Content-Type:') !== 0;
            }));
            $headers[] = 'Content-Type: application/octet-stream';
            if (!isset($_GET['filename']) || $_GET['filename'] === '') {
                $fname = basename((string)($_FILES['file']['name'] ?? 'firmware.bin'));
                $sep = (strpos($targetUrl, '?') !== false) ? '&' : '?';
                $targetUrl .= $sep . 'filename=' . rawurlencode($fname);
            }
        }
        $ch = curl_init($targetUrl);
        $opts = [
            CURLOPT_CUSTOMREQUEST => $method,
            CURLOPT_HTTPHEADER => $headers,
            CURLOPT_RETURNTRANSFER => true,
            CURLOPT_HEADER => true,
            CURLOPT_TIMEOUT => 120,
        ];
        if ($body !== false && $body !== '' && !in_array($method, ['GET', 'HEAD'], true)) {
            $opts[CURLOPT_POSTFIELDS] = $body;
        }
        curl_setopt_array($ch, $opts);
        $raw = curl_exec($ch);
        $code = curl_getinfo($ch, CURLINFO_HTTP_CODE);
        $hdrSize = curl_getinfo($ch, CURLINFO_HEADER_SIZE);
        curl_close($ch);

        if ($raw === false) {
            http_response_code(502);
            header('Content-Type: application/json; charset=utf-8');
            echo json_encode(['error' => ['code' => 'bad_gateway', 'message' => 'Rust UI engine unreachable']]);
            return;
        }
        http_response_code($code);
        foreach (explode("\r\n", substr($raw, 0, $hdrSize)) as $line) {
            if (stripos($line, 'Content-Type:') === 0 ||
                stripos($line, 'Cache-Control:') === 0 ||
                stripos($line, 'Content-Disposition:') === 0 ||
                stripos($line, 'Config-Revision:') === 0) {
                header($line);
            }
        }
        echo substr($raw, $hdrSize);
    }
}