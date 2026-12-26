<?php
// For the program itself: it carries its own access key, not the PIN.
require __DIR__ . '/lib.php';
if (!hash_equals($C['access'], hash('sha256', $_SERVER['HTTP_X_NREMOTE'] ?? ''))) { http_response_code(404); exit; }
if (($_GET['f'] ?? '') === 'setup') send_setup($C);
header('Content-Type: application/json');
header('Cache-Control: no-store');
readfile(__DIR__ . '/private/version.json');
