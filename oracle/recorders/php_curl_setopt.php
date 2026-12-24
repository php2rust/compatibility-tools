<?php
// Gives every option of curl_setopt() values of every type, each on a new
// handle whose curl_errno() is 43: the result, or the exception, then
// curl_errno(), and the errors. Options with the same answers share a group.
//
// A resource and a handle count as their number where an option takes an int.
// The numbers depend on what PHP did before, so they are fixed here, and the
// same option also gets that number as an int.
//
// Run on PHP 8.4.27 with curl-sys's libcurl 8.22.0 (curl.Dockerfile).

error_reporting(\E_ALL);

final class Text
{
    public function __toString(): string
    {
        return 'text';
    }
}

// The first one with this number or a higher one.
$numbered = static function (callable $make, callable $number, int $least): mixed {
    $kept = [];
    while ($number($value = $make()) < $least) {
        $kept[] = $value;
    }

    return $value;
};
$stream = $numbered(static fn () => fopen('php://temp', 'w+'), get_resource_id(...), 1001);
$readOnly = $numbered(static fn () => fopen('php://memory', 'r'), get_resource_id(...), 2001);
$closed = fopen('php://temp', 'w+');
fclose($closed);
$handle = $numbered(curl_init(...), spl_object_id(...), 3001);
$multi = $numbered(curl_multi_init(...), spl_object_id(...), 4001);
// php2rs_compatibility_tools::curl's tests/setopt.rs has the same values
$values = [
    'null' => null,
    'true' => true,
    'false' => false,
    'zero' => 0,
    'one' => 1,
    'five' => 5,
    'negative' => -1,
    'big' => 1 << 40,
    'float' => 1.5,
    'text' => 'abc',
    'number' => '7',
    'empty text' => '',
    'null byte' => "a\0b",
    'empty array' => [],
    'array' => ['x'],
    'array with a null byte' => ["a\0b"],
    'nested array' => [[1]],
    'object' => new stdClass(),
    'stringable' => new Text(),
    'closure' => static fn () => 0,
    'stream' => $stream,
    'number of the stream' => (int) $stream,
    'read-only stream' => $readOnly,
    'number of the read-only stream' => (int) $readOnly,
    'closed stream' => $closed,
    'number of the closed stream' => (int) $closed,
    'curl handle' => $handle,
    'number of the curl handle' => (int) $handle,
    'multi handle' => $multi,
    'number of the multi handle' => (int) $multi,
    'share handle' => curl_share_init(),
];

$options = [];
foreach (get_defined_constants(true)['curl'] as $name => $option) {
    if (str_starts_with($name, 'CURLOPT_') || 'CURLINFO_HEADER_OUT' === $name) {
        $options[$option] ??= $name;
    }
}
$options += [999999 => 'unknown', -5 => 'negative'];

set_error_handler(static function (int $level, string $message) use (&$errors) {
    $errors[] = [$level, $message];

    return true;
});
$groups = [];
foreach ($options as $option => $name) {
    $answers = [];
    foreach ($values as $kind => $value) {
        $errors = [];
        $handle = curl_init();
        curl_setopt($handle, \CURLOPT_PORT, -1);
        try {
            $answer = [curl_setopt($handle, $option, $value)];
        } catch (Throwable $e) {
            $answer = [$e::class, $e->getMessage()];
        }
        $answer[] = curl_errno($handle);
        $answers[$kind] = $errors ? [...$answer, $errors] : $answer;
    }
    $key = json_encode($answers, \JSON_THROW_ON_ERROR);
    $groups[$key] ??= ['options' => [], 'answers' => $answers];
    $groups[$key]['options'][$name] = $option;
}
$numbers = array_filter($values, static fn (string $kind) => str_starts_with($kind, 'number of '), \ARRAY_FILTER_USE_KEY);
$document = ['numbers' => $numbers, 'groups' => array_values($groups)];
$json = json_encode($document, \JSON_PRETTY_PRINT | \JSON_UNESCAPED_SLASHES | \JSON_THROW_ON_ERROR);
echo $json, "\n";
