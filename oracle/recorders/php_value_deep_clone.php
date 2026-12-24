<?php
// var-exporter's DeepCloner (symfony/polyfill-deepclone), for
// crates/php2rs-compatibility-tools/tests/value/data/deep_clone.json (scripts/record.sh
// value-deep-clone): isStaticValue(), the copy (serialize() of it), whether
// a copied object is a new instance, whether two references to one object
// stay one object, and the exception for values that cannot be copied.
// Loads symfony/demo's vendor/ (the php-symfony service).

ini_set('display_errors', 'stderr');
require '/demo/vendor/autoload.php';

use Symfony\Component\VarExporter\DeepCloner;

enum Suit
{
    case Hearts;
    case Spades;
}

class Point
{
    public $x = 1;
    public $y = 2;
}

function std(array $properties): stdClass
{
    return (object) $properties;
}

$shared = std(['a' => 1]);
$closed = fopen('php://memory', 'r');
fclose($closed);

$cases = [
    'int' => 1,
    'float' => 1.5,
    'string' => 'a:b',
    'null' => null,
    'true' => true,
    'array' => [1, 'x', [2, 3]],
    'enum' => Suit::Hearts,
    'array_of_enums' => ['h' => Suit::Hearts, 's' => Suit::Spades],
    'std' => std(['a' => 1, 'b' => [1, 2]]),
    'std_nested' => std(['child' => std(['n' => 'v'])]),
    'shared' => [$shared, $shared],
    'array_object' => new ArrayObject([1, 2]),
    'array_iterator' => new ArrayIterator(['k' => 'v']),
    'point' => new Point(),
    'resource' => fopen('php://memory', 'r'),
    'closed_resource' => $closed,
    'closure' => function () {},
];

$out = [];
foreach ($cases as $name => $value) {
    $case = ['name' => $name];
    try {
        $cloner = new DeepCloner($value, null, true);
        $copy = $cloner->clone(null, true);
        $case['static'] = $cloner->isStaticValue();
        $case['serialized'] = serialize($copy);
        $case['same_serialized'] = serialize($value) === $case['serialized'];
        if (is_object($value)) {
            $case['new_instance'] = $copy !== $value;
        }
        if ('shared' === $name) {
            $case['still_shared'] = $copy[0] === $copy[1];
            $case['new_instance'] = $copy[0] !== $value[0];
        }
    } catch (Throwable $e) {
        $case['error'] = ['class' => get_class($e), 'message' => $e->getMessage(), 'is_exception' => $e instanceof Exception];
    }
    $out[] = $case;
}

echo json_encode(['php' => PHP_VERSION, 'cases' => $out], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE), "\n";
