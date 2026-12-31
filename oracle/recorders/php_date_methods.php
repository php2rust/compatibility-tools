<?php
// The methods that change a DateTime or make another DateTimeImmutable, and
// DateTimeInterface::diff() with DateInterval::format(), for
// crates/php2rs-compatibility-tools/tests/date/data/methods.json
// (scripts/record.sh date-methods).
//
// A case has the calls in their order: the first one is a method of the
// date, each later one a method of what the call before gave. `result` is
// the last answer, and `date` the first date after all calls.

error_reporting(E_ALL);
ini_set('display_errors', 'stderr');

function argument(mixed $value): mixed
{
    return match (is_array($value) ? key($value) : null) {
        'interval' => new DateInterval($value['interval']),
        'text' => DateInterval::createFromDateString($value['text']),
        'date' => new DateTimeImmutable($value['date'], new DateTimeZone('UTC')),
        'zone' => new DateTimeZone($value['zone']),
        default => $value,
    };
}

function shown(mixed $value): mixed
{
    return match (true) {
        $value instanceof DateTimeInterface => [$value::class, $value->format('Y-m-d H:i:s.u e')],
        $value instanceof DateInterval => [$value::class, $value->format('%R %y %m %d %h %i %s %f %a')],
        default => $value,
    };
}

$chains = [
    'setTimezone' => [['setTimezone', ['zone' => 'Asia/Tokyo']]],
    'setTimezone of a text' => [['setTimezone', 'Asia/Tokyo']],
    'modify' => [['modify', '+1 month']],
    'modify and format' => [['modify', 'last day of next month'], ['format', 'l j F Y']],
    'modify, wrong' => [['modify', 'Bad Date']],
    'modify of a number' => [['modify', []]],
    'setTimestamp' => [['setTimestamp', 86400]],
    'setTimestamp of a text' => [['setTimestamp', 'x']],
    'setDate' => [['setDate', 2024, 2, 30]],
    'setDate without a day' => [['setDate', 2024, 2]],
    'setISODate' => [['setISODate', 2024, 5]],
    'setISODate with a day' => [['setISODate', 2024, 5, 7]],
    'setTime' => [['setTime', 25, 61]],
    'setTime with all parts' => [['setTime', 1, 2, 3, 4]],
    'setTime of a text' => [['setTime', '7', 5]],
    'setMicrosecond' => [['setMicrosecond', 42]],
    'setMicrosecond, wrong' => [['setMicrosecond', 1000000]],
    'add' => [['add', ['interval' => 'P1M2DT3H']]],
    'add twice' => [['add', ['interval' => 'P1D']], ['add', ['interval' => 'P1D']]],
    'add of a text' => [['add', 'P1D']],
    'add of a relative interval' => [['add', ['text' => '3 days 2 hours']]],
    'add of a weekday' => [['add', ['text' => 'next monday']]],
    'sub' => [['sub', ['interval' => 'P1Y2M']]],
    'sub of a relative interval' => [['sub', ['text' => '3 days']]],
    'diff' => [['diff', ['date' => '2024-03-05 12:00']]],
    'diff of an earlier date' => [['diff', ['date' => '2019-12-31']]],
    'absolute diff' => [['diff', ['date' => '2019-12-31'], true]],
    'diff and format' => [['diff', ['date' => '2024-03-05']], ['format', '%a days, %R%m months, %%']],
    'diff of a text' => [['diff', '2024-03-05']],
];
$out = [];
foreach (['DateTimeImmutable', 'DateTime'] as $class) {
    foreach ($chains as $name => $chain) {
        $date = new $class('2023-01-31 10:20:30.5', new DateTimeZone('UTC'));
        $case = ['name' => $name, 'class' => $class, 'calls' => $chain];
        $value = $date;
        try {
            foreach ($chain as $call) {
                $value = $value->{array_shift($call)}(...array_map(argument(...), $call));
            }
            $case['result'] = shown($value);
        } catch (Throwable $error) {
            $case['error'] = [$error::class, $error->getMessage()];
        }
        $case['date'] = shown($date);
        $out[] = $case;
    }
}

echo json_encode($out, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR), "\n";
