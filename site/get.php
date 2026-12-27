<?php
// For the program itself: it carries its own access key, not the PIN.
require __DIR__ . '/lib.php';
if (!hash_equals($C['access'], hash('sha256', $_SERVER['HTTP_X_NREMOTE'] ?? ''))) { http_response_code(404); exit; }
$f = $_GET['f'] ?? '';
if ($f === 'setup' || $f === 'apk') send_setup($C, $f === 'apk');
header('Content-Type: application/json');
header('Cache-Control: no-store');
readfile(__DIR__ . ($f === 'phone' ? '/private/phone.json' : '/private/version.json'));
