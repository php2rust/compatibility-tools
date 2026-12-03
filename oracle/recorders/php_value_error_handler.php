<?php
// PHP's E_WARNING for an array converted to a string, as an error
// handler sees it: (string) and "." on arrays, with no handler, with a
// handler that throws an ErrorException, with one that handles the
// warning (returns true), and with one whose mask leaves warnings out.
$operations = [
    'cast' => static fn ($v) => (string) $v,
    'concat_left' => static fn ($v) => $v.'x',
    'concat_right' => static fn ($v) => 'x'.$v,
];
$values = ['empty' => [], 'list' => [1, 2], 'map' => ['a' => 1]];

function outcome(callable $f): array
{
    try {
        return ['result', $f()];
    } catch (Throwable $e) {
        return ['thrown', $e::class, $e->getMessage(), $e instanceof ErrorException ? $e->getSeverity() : null];
    }
}

$cases = [];
foreach ($operations as $op => $f) {
    foreach ($values as $name => $value) {
        $case = ['operation' => $op, 'value' => $name];

        $case['no_handler'] = outcome(static fn () => @$f($value));

        set_error_handler(static function (int $type, string $message): bool {
            throw new ErrorException($message, 0, $type);
        });
        $case['throwing'] = outcome(static fn () => $f($value));
        restore_error_handler();

        $seen = [];
        set_error_handler(static function (int $type, string $message) use (&$seen): bool {
            $seen[] = [$type, $message];

            return true;
        });
        $case['handled'] = [outcome(static fn () => $f($value)), $seen];
        restore_error_handler();

        $seen = [];
        set_error_handler(static function (int $type, string $message) use (&$seen): bool {
            $seen[] = [$type, $message];

            return true;
        }, E_NOTICE | E_DEPRECATED);
        $case['masked'] = [outcome(static fn () => @$f($value)), $seen];
        restore_error_handler();

        $cases[] = $case;
    }
}
echo json_encode(['E_WARNING' => E_WARNING, 'E_NOTICE' => E_NOTICE, 'E_DEPRECATED' => E_DEPRECATED, 'cases' => $cases], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES), "\n";
