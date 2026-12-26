<?php
if (basename($_SERVER['SCRIPT_FILENAME']) === 'lib.php') { http_response_code(404); exit; }
ini_set('display_errors', '0');
$C = require __DIR__ . '/private/config.php';

/** Sends the installer; the name on disk never shows. */
function send_setup(array $C): void {
    $f = __DIR__ . '/private/' . $C['file'];
    if (!is_file($f)) { http_response_code(503); exit; }
    while (ob_get_level()) ob_end_clean();
    @ini_set('zlib.output_compression', '0');
    set_time_limit(0);
    header('Content-Type: application/octet-stream');
    header('Content-Disposition: attachment; filename="Nremote-setup.exe"');
    header('Content-Length: ' . filesize($f));
    header('Cache-Control: no-store');
    readfile($f);
    exit;
}
