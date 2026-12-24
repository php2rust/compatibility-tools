<?php
// error_reporting(), the @ operator, set_error_handler() and
// restore_error_handler() as a stack, trigger_error() and error_get_last(),
// for crates/php2rs-compatibility-tools/tests/value/data/error_state.json (scripts/record.sh
// value-error-state). Each scenario is a list of what it logged, in order;
// tests/error_state.rs runs the same steps. "error" entries are
// error_get_last() without its file and line.

ini_set('display_errors', '0');
ini_set('log_errors', '0');

$log = [];
function note(mixed $entry): void
{
    $GLOBALS['log'][] = $entry;
}
function handler(string $name, mixed $answer = true): Closure
{
    return static function (int $errno, string $errstr) use ($name, $answer): mixed {
        note([$name, $errno, $errstr, error_reporting()]);

        return $answer;
    };
}
function last(): ?array
{
    $error = error_get_last();

    return $error ? [$error['type'], $error['message']] : null;
}
function attempt(callable $f): mixed
{
    try {
        return $f();
    } catch (Throwable $e) {
        return [$e::class, $e->getMessage()];
    }
}

$scenarios = [
    'error_reporting returns the old level' => static function (): void {
        note(error_reporting());
        note(error_reporting(E_WARNING));
        note(error_reporting());
        note(error_reporting(E_ALL));
        note(error_reporting(-1));
        note(error_reporting());
    },
    'silence keeps the fatal levels' => static function (): void {
        note(@error_reporting());
        error_reporting(E_WARNING | E_USER_ERROR);
        note(@error_reporting());
        error_reporting(E_WARNING);
        note(@error_reporting());
        error_reporting(0);
        note(@error_reporting());
        note(error_reporting());
    },
    'a level set inside silence' => static function (): void {
        $set = static function (int $level): int {
            error_reporting($level);

            return error_reporting();
        };
        note(@$set(E_NOTICE));
        note(error_reporting());
        error_reporting(E_ALL);
        note(@$set(E_USER_ERROR));
        note(error_reporting());
        error_reporting(E_ALL);
        note(@$set(0));
        note(error_reporting());
        error_reporting(E_USER_ERROR);
        note(@$set(E_ERROR));
        note(error_reporting());
    },
    'silence is nested and restored after a throw' => static function (): void {
        note(@(static fn () => [@error_reporting(), error_reporting()])());
        note(error_reporting());
        note(attempt(static fn () => @(static function (): void {
            throw new LogicException('x');
        })()));
        note(error_reporting());
    },
    'a silenced error reaches the handler' => static function (): void {
        set_error_handler(handler('h'));
        note(@trigger_error('m', E_USER_WARNING));
        error_reporting(0);
        note(trigger_error('n', E_USER_NOTICE));
        note(last());
    },
    'levels and defaults' => static function (): void {
        set_error_handler(handler('h'));
        note(trigger_error('default'));
        note(trigger_error('w', E_USER_WARNING));
        note(trigger_error('n', E_USER_NOTICE));
        note(trigger_error('d', E_USER_DEPRECATED));
        note(trigger_error('e', E_USER_ERROR));
        foreach ([0, 1, E_WARNING, E_DEPRECATED, E_USER_WARNING | E_USER_NOTICE, -1] as $level) {
            note(attempt(static fn () => trigger_error('bad', $level)));
        }
    },
    'the previous handler is returned' => static function (): void {
        $a = handler('a');
        $b = handler('b');
        note(set_error_handler($a));
        note(set_error_handler($b) === $a);
        trigger_error('1');
        note(restore_error_handler());
        trigger_error('2');
        note(restore_error_handler());
        trigger_error('3');
        note(last());
        note(restore_error_handler());
        note(set_error_handler(null));
    },
    'a null handler hides the previous one' => static function (): void {
        $a = handler('a');
        set_error_handler($a);
        note(set_error_handler(null) === $a);
        trigger_error('1');
        note(last());
        note(set_error_handler(null));
        restore_error_handler();
        trigger_error('2');
        restore_error_handler();
        trigger_error('3');
        note(last());
        restore_error_handler();
        trigger_error('4');
        note(last());
    },
    'an earlier handler is not asked' => static function (): void {
        set_error_handler(handler('a'));
        set_error_handler(handler('b'), E_USER_WARNING);
        trigger_error('1', E_USER_NOTICE);
        note(last());
        trigger_error('2', E_USER_WARNING);
        restore_error_handler();
        trigger_error('3', E_USER_NOTICE);
    },
    'the mask comes back with its handler' => static function (): void {
        set_error_handler(handler('a'), E_USER_WARNING);
        set_error_handler(handler('b'));
        restore_error_handler();
        trigger_error('1', E_USER_NOTICE);
        trigger_error('2', E_USER_WARNING);
    },
    'what a handler answers' => static function (): void {
        foreach ([true, false, null, 0, ''] as $answer) {
            error_clear_last();
            set_error_handler(handler('h', $answer));
            note(trigger_error('m', E_USER_WARNING));
            note(last());
            restore_error_handler();
        }
    },
    'a handler calls the previous one' => static function (): void {
        set_error_handler(handler('a', false), E_USER_NOTICE);
        $previous = null;
        $previous = set_error_handler(static function (int $errno, string $errstr) use (&$previous): bool {
            note(['b', $errno]);

            return $previous($errno, $errstr);
        });
        trigger_error('1', E_USER_WARNING);
        note(last());
    },
    'error_get_last and error_clear_last' => static function (): void {
        note(last());
        @trigger_error('silenced', E_USER_NOTICE);
        note(last());
        error_reporting(0);
        trigger_error('not reported', E_USER_WARNING);
        note(last());
        set_error_handler(handler('h'));
        trigger_error('handled');
        note(last());
        error_clear_last();
        note(last());
    },
    'a handler that throws' => static function (): void {
        $h = static function (int $errno, string $errstr): never {
            throw new ErrorException($errstr, 0, $errno);
        };
        set_error_handler($h);
        note(attempt(static fn () => trigger_error('m', E_USER_WARNING)));
        note(last());
        note(set_error_handler(null) === $h);
    },
    'an error inside a handler' => static function (): void {
        set_error_handler(handler('a'));
        set_error_handler(static function (int $errno, string $errstr): bool {
            note(['b', $errstr]);
            trigger_error('inner', E_USER_WARNING);
            note(last());

            return true;
        });
        trigger_error('outer');
        note(last());
        trigger_error('again');
    },
    'the current handler inside a handler' => static function (): void {
        set_error_handler(handler('a'));
        set_error_handler($b = static function (int $errno, string $errstr): bool {
            note(['b', $errstr]);
            note(set_error_handler(null));
            note(restore_error_handler());

            return true;
        });
        trigger_error('1');
        note(set_error_handler(null) === $b);
    },
    'a handler installed inside a handler' => static function (): void {
        set_error_handler($a = handler('a'));
        set_error_handler(static function (int $errno, string $errstr): bool {
            note(['b', $errstr]);
            set_error_handler(handler('c'));
            trigger_error('inner');

            return true;
        });
        trigger_error('1');
        trigger_error('2');
        restore_error_handler();
        trigger_error('3');
        restore_error_handler();
        trigger_error('4');
        restore_error_handler();
        trigger_error('5');
        note(last());
    },
    'a handler restored inside itself' => static function (): void {
        set_error_handler(handler('a'));
        set_error_handler(static function (int $errno, string $errstr): bool {
            note(['b', $errstr]);
            restore_error_handler();
            trigger_error('inner');

            return true;
        });
        trigger_error('1');
        trigger_error('2');
        restore_error_handler();
        trigger_error('3');
        note(last());
    },
    'an engine warning follows the same path' => static function (): void {
        note(@(string) []);
        note(last());
        error_clear_last();
        set_error_handler(handler('h', false));
        note((string) []);
        note(last());
    },
];

$out = [];
foreach ($scenarios as $name => $scenario) {
    $log = [];
    error_reporting(E_ALL);
    error_clear_last();
    $scenario();
    $out[$name] = $log;
    for ($i = 0; $i < 10; ++$i) {
        restore_error_handler();
    }
}
error_reporting(E_ALL);

// trigger_error("e", E_USER_ERROR) inside try/catch (\Throwable), each in its
// own process: what it printed (the shutdown function prints the last
// error) and its exit status
$scriptEnds = [];
foreach ([
    'no handler' => 'trigger_error("e", E_USER_ERROR);',
    'silenced' => '@trigger_error("e", E_USER_ERROR);',
    'handler answers false' => 'set_error_handler(static fn () => false); trigger_error("e", E_USER_ERROR);',
    'mask without the level' => 'set_error_handler(static fn () => true, E_USER_WARNING); trigger_error("e", E_USER_ERROR);',
    'handler answers true' => 'set_error_handler(static fn () => true); trigger_error("e", E_USER_ERROR);',
    'handler throws' => 'set_error_handler(static function (int $n, string $m) { if (E_USER_ERROR === $n) { throw new LogicException($m); } }); trigger_error("e", E_USER_ERROR);',
] as $name => $code) {
    $code = 'ini_set("display_errors", "0"); register_shutdown_function(static function () { echo "|", json_encode(error_get_last() ? [error_get_last()["type"], error_get_last()["message"]] : null); });'
        . 'try { ' . $code . ' echo "after"; } catch (\Throwable $e) { echo "caught ", $e::class; }';
    $lines = [];
    exec(PHP_BINARY . ' -r ' . escapeshellarg($code), $lines, $status);
    $scriptEnds[$name] = [implode("\n", $lines), $status];
}

$constants = [];
foreach (['E_ERROR', 'E_WARNING', 'E_PARSE', 'E_NOTICE', 'E_CORE_ERROR', 'E_CORE_WARNING', 'E_COMPILE_ERROR', 'E_COMPILE_WARNING', 'E_USER_ERROR', 'E_USER_WARNING', 'E_USER_NOTICE', 'E_RECOVERABLE_ERROR', 'E_DEPRECATED', 'E_USER_DEPRECATED', 'E_ALL'] as $name) {
    $constants[$name] = constant($name);
}

echo json_encode(['php' => PHP_VERSION, 'constants' => $constants, 'scenarios' => $out, 'script_ends' => $scriptEnds], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_THROW_ON_ERROR), "\n";
