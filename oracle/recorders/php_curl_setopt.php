<?php
// Gives every option of curl_setopt() values of every type, each on a new
// handle: the result and curl_errno(), or the exception, and the errors.
// Options with the same answers share a group.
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

$closed = fopen('php://temp', 'w+');
fclose($closed);
// php2rust-curl's tests/setopt.rs has the same values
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
    'stream' => fopen('php://temp', 'w+'),
    'read-only stream' => fopen('php://memory', 'r'),
    'closed stream' => $closed,
    'curl handle' => curl_init(),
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
        try {
            $answer = [curl_setopt($handle, $option, $value), curl_errno($handle)];
        } catch (Throwable $e) {
            $answer = [$e::class, $e->getMessage()];
        }
        $answers[$kind] = $errors ? [...$answer, $errors] : $answer;
    }
    $key = json_encode($answers, \JSON_THROW_ON_ERROR);
    $groups[$key] ??= ['options' => [], 'answers' => $answers];
    $groups[$key]['options'][$name] = $option;
}
$json = json_encode(array_values($groups), \JSON_PRETTY_PRINT | \JSON_UNESCAPED_SLASHES | \JSON_THROW_ON_ERROR);
echo $json, "\n";
