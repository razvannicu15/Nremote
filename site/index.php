<?php
require __DIR__ . '/lib.php';
session_set_cookie_params(['lifetime' => 0, 'path' => dirname($_SERVER['SCRIPT_NAME']) ?: '/', 'secure' => !empty($_SERVER['HTTPS']), 'httponly' => true, 'samesite' => 'Strict']);
session_name('nremote');
session_start();
header('Cache-Control: no-store');
header("Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; img-src data:; form-action 'self'; frame-ancestors 'none'; base-uri 'none'");

const TRIES = 5;      // wrong PINs in a row
const PAUSE = 1800;   // seconds, for everyone: there is one user

$file = __DIR__ . '/private/tries.json';
$wrong = $locked = false;
if ($_SERVER['REQUEST_METHOD'] === 'POST') {
    $h = fopen($file, 'c+');
    flock($h, LOCK_EX);
    $t = json_decode(stream_get_contents($h), true) ?: ['n' => 0, 'at' => 0];
    if ($t['n'] >= TRIES && time() - $t['at'] >= PAUSE) $t['n'] = 0;
    if ($t['n'] >= TRIES) {
        $locked = true;
    } else {
        $pin = preg_replace('/\D/', '', $_POST['pin'] ?? '');
        if (strlen($pin) >= 10 && password_verify($pin, $C['pin'])) {
            $t['n'] = 0;
            session_regenerate_id(true);
            $_SESSION['ok'] = time();
        } else {
            $t = ['n' => $t['n'] + 1, 'at' => time()];
            $wrong = true;
            $locked = $t['n'] >= TRIES;
        }
        ftruncate($h, 0); rewind($h); fwrite($h, json_encode($t));
    }
    fclose($h);
    if (!$wrong && !$locked) { header('Location: ./'); exit; }
}
$ok = time() - ($_SESSION['ok'] ?? 0) < 900;
foreach (['setup' => false, 'apk' => true] as $k => $phone) if ($ok && isset($_GET[$k])) { session_write_close(); send_setup($C, $phone); }
// The device in hand comes first.
$phone = stripos($_SERVER['HTTP_USER_AGENT'] ?? '', 'Android') !== false;
?>
<!doctype html>
<html lang="ro">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex, nofollow">
<title>Nremote</title>
<style>
:root{--bg:#ebeff5;--sf:#fff;--ln:#d3dae4;--tx:#17202c;--mu:#566273;--ac:#0f56c4;--on:#fff;--dg:#b3202a}
@media(prefers-color-scheme:dark){:root{--bg:#14171c;--sf:#1c2026;--ln:#343b45;--tx:#e7ebf0;--mu:#a3aebc;--ac:#8db5ff;--on:#0a1a36;--dg:#ff9a94}}
*{box-sizing:border-box}
body{margin:0;min-height:100vh;display:grid;place-items:center;padding:16px;background:var(--bg);color:var(--tx);font:16px/1.45 "Segoe UI",system-ui,sans-serif}
main{width:100%;max-width:380px;background:var(--sf);border:1px solid var(--ln);border-radius:12px;padding:28px}
h1{display:flex;align-items:center;gap:10px;margin:0 0 22px;font-size:21px}
label{display:block;margin-bottom:8px;color:var(--mu)}
input{width:100%;height:52px;padding:0 14px;border:1px solid var(--mu);border-radius:8px;background:var(--bg);color:var(--tx);font:600 20px Consolas,ui-monospace,monospace;letter-spacing:2px}
button,.b{display:flex;align-items:center;justify-content:center;width:100%;height:48px;margin-top:16px;border:0;border-radius:8px;background:var(--ac);color:var(--on);font:600 16px "Segoe UI",system-ui,sans-serif;text-decoration:none;cursor:pointer}
.q{background:transparent;border:1px solid var(--ln);color:var(--tx)}
:focus-visible{outline:2px solid var(--ac);outline-offset:2px}
p{margin:12px 0 0}.e{color:var(--dg)}.v{color:var(--mu);margin:0}
</style>
</head>
<body>
<main>
<h1><svg width="30" height="30" viewBox="0 0 26 26" fill="none" stroke="var(--ac)" stroke-width="2" stroke-linejoin="round" stroke-linecap="round" aria-hidden="true"><rect x="2" y="4" width="22" height="15" rx="2"/><path d="M9 23h8M9 15V8l8 7V8"/></svg>Nremote</h1>
<?php if ($ok): ?>
<p class="v">Versiunea <?= htmlspecialchars($C['version']) ?></p>
<?php foreach ($phone ? ['apk' => 'Android', 'setup' => 'Windows'] : ['setup' => 'Windows', 'apk' => 'Android'] as $k => $n): ?>
<a class="b<?= $k === ($phone ? 'apk' : 'setup') ? '' : ' q' ?>" href="?<?= $k ?>">Descarcă pentru <?= $n ?></a>
<?php endforeach ?>
<?php else: ?>
<form method="post" autocomplete="off">
<label for="pin">PIN</label>
<input id="pin" name="pin" type="password" inputmode="numeric" maxlength="24" required autofocus>
<?php if ($locked): ?><p class="e" role="alert">Prea multe încercări. Revino peste o jumătate de oră.</p>
<?php elseif ($wrong): ?><p class="e" role="alert">PIN greșit.</p><?php endif ?>
<button>Continuă</button>
</form>
<?php endif ?>
</main>
</body>
</html>
