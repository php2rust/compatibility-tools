<?php
// json_encode() of values with reference cycles, for
// crates/php2rs-compatibility-tools/tests/value/data/json_recursion.json
// (scripts/record.sh value-json-recursion). A cycle cannot be written as a
// typed value, so each value has a name that the Rust test builds too. A
// case is [name, flags, depth, result], with the results of
// php_value_json.php.

error_reporting(E_ALL);

// jsonSerialize() returns what $returns makes of the object.
final class Serializes implements \JsonSerializable
{
    public int $n = 1;

    public function __construct(private \Closure $returns)
    {
    }

    public function jsonSerialize(): mixed
    {
        return ($this->returns)($this);
    }
}

$self = (object) [];
$self->recursion = $self;
$inArray = (object) ['a' => 1];
$inArray->list = [1, $inArray, 2];
$a = (object) ['name' => 'a'];
$b = (object) ['name' => 'b', 'a' => $a];
$a->b = $b;
$shared = (object) ['v' => 1];

$values = [
    'self' => $self,
    'self in array' => [$self, 'after'],
    'object in its array' => $inArray,
    'mutual' => $a,
    'mutual from the other' => [$b, $a],
    'shared, not a cycle' => [$shared, $shared, (object) ['s' => $shared]],
    'invalid utf-8 before' => ["\xff", $self],
    'invalid utf-8 after' => [$self, "\xff"],
    'inf before' => [INF, $self],
    'inf after' => [$self, INF],
    'returns itself' => new Serializes(static fn ($o) => $o),
    'returns itself twice' => [$s = new Serializes(static fn ($o) => $o), $s],
    'returns itself in an array' => new Serializes(static fn ($o) => [$o]),
    'returns a cycle' => new Serializes(static fn () => $self),
];

$out = [];
foreach ($values as $name => $value) {
    foreach ([0, JSON_PARTIAL_OUTPUT_ON_ERROR, JSON_THROW_ON_ERROR, JSON_PRESERVE_ZERO_FRACTION | JSON_THROW_ON_ERROR, JSON_PARTIAL_OUTPUT_ON_ERROR | JSON_THROW_ON_ERROR, JSON_PARTIAL_OUTPUT_ON_ERROR | JSON_PRETTY_PRINT] as $flags) {
        foreach ([512, 0, 1, 2, 3] as $depth) {
            try {
                $json = json_encode($value, $flags, $depth);
                $error = JSON_THROW_ON_ERROR === ($flags & (JSON_THROW_ON_ERROR | JSON_PARTIAL_OUTPUT_ON_ERROR)) ? null : json_last_error();
                $result = false === $json ? ['false', $error, json_last_error_msg()] : ['json', base64_encode($json), $error];
            } catch (\JsonException $e) {
                $result = ['throws', $e::class, $e->getCode(), $e->getMessage(), null];
            }
            $out[] = [$name, $flags, $depth, $result];
        }
    }
}

echo json_encode(['encode' => $out], JSON_THROW_ON_ERROR), "\n";
