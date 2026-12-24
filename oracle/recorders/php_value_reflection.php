<?php
// Engine checks at a method call and a property access from global scope,
// for crates/php2rs-compatibility-tools/tests/value/data/reflection.json
// (scripts/record.sh value-reflection), in coercive mode (no strict_types).
//
// "types": per declared type, its canonical string ((string) of the
// ReflectionType) and, per input value, what a parameter, a return value
// and a typed property make of it: the coerced value or ["throws", class,
// message], with the deprecations raised; "property_strict" is the typed
// property written from code with declare(strict_types=1). Messages have ", called in FILE
// on line N" and " in FILE on line N" taken out.
//
// "cases": fixed checks (argument count, visibility, readonly, asymmetric
// visibility, hooks, uninitialized and undefined properties).

error_reporting(E_ALL);
ini_set('display_errors', 'stderr');

require __DIR__ . '/lib/typed.php';

final class Deprecations
{
    public static array $raised = [];
}

set_error_handler(static function (int $level, string $message): bool {
    Deprecations::$raised[] = [$level, clean($message)];

    return true;
});

function clean(string $message): string
{
    $message = preg_replace('/, called in \S+ on line \d+/', '', $message);

    return preg_replace('/ in \S+ on line \d+/', '', $message);
}

/// The result of $f with the deprecations it raised.
function attempt(callable $f): array
{
    Deprecations::$raised = [];
    try {
        $result = $f();
        // objects by class: the readers compare the instance's class only
        $result = \is_object($result) ? ['object', get_debug_type($result), []] : typed_value($result);
    } catch (\Throwable $e) {
        $result = ['throws', $e::class, clean($e->getMessage())];
    }

    return [$result, Deprecations::$raised];
}

class Base
{
}

class Child extends Base
{
}

$values = [
    null,
    true,
    false,
    0,
    1,
    -7,
    1.0,
    1.5,
    -0.0,
    1e20,
    NAN,
    INF,
    '',
    '0',
    '1',
    '-7',
    '1.0',
    '1.5',
    '1e2',
    ' 1',
    '1 ',
    '1abc',
    'abc',
    '0x1A',
    [],
    [1, 2],
    new \stdClass(),
    new \DateTimeImmutable('2020-01-02 03:04:05', new \DateTimeZone('UTC')),
    new \DateTime('2020-01-02 03:04:05', new \DateTimeZone('UTC')),
    new \ArrayObject([1]),
    new Child(),
];

$types = [
    'int', 'float', 'string', 'bool', 'array', 'iterable', 'object', 'mixed',
    'false', 'true', 'null|int',
    '?int', '?string', '?float', '?bool', '?array',
    'int|string', 'string|int', 'int|float', 'float|string', 'int|bool',
    'bool|string', 'int|float|string', 'int|float|bool', 'string|bool|null',
    'array|bool', 'array|string', 'float|bool', 'int|string|null',
    'DateTimeImmutable', 'DateTimeInterface', 'Countable', '?Countable',
    'Traversable', 'Countable&Traversable', '(Countable&Traversable)|null',
    'DateTime|string', 'Base', 'Child', 'self', 'stdClass|int',
    'callable', '?iterable',
];

$out = ['types' => [], 'cases' => []];
foreach ($types as $n => $type) {
    eval('class Arg'.$n.' { public function m('.$type.' $value) { return $value; } }');
    $returnType = 'self' === $type ? 'Base' : $type;
    eval('class Ret'.$n.' { public function m($value): '.$returnType.' { return $value; } }');
    $propertyType = 'callable' === $type ? null : $returnType;
    if (null !== $propertyType) {
        eval('class Prop'.$n.' { public '.$propertyType.' $p; }');
        eval('declare(strict_types=1); function strictProp'.$n.'(object $object, mixed $value): mixed { $object->p = $value; return $object->p; }');
    }
    $arg = 'Arg'.$n;
    $ret = 'Ret'.$n;
    $prop = 'Prop'.$n;
    $entry = [
        'type' => $type,
        'canonical' => (string) (new \ReflectionMethod($arg, 'm'))->getParameters()[0]->getType(),
        'values' => [],
    ];
    foreach ($values as $value) {
        $entry['values'][] = [
            'value' => typed_value($value),
            'class' => get_debug_type($value),
            'argument' => attempt(static fn () => (new $arg())->m($value)),
            'return' => attempt(static fn () => (new $ret())->m($value)),
            'property' => null === $propertyType ? null : attempt(static function () use ($prop, $value) {
                $object = new $prop();
                $object->p = $value;

                return $object->p;
            }),
            'property_strict' => null === $propertyType ? null : attempt(static fn () => ('strictProp'.$n)(new $prop(), $value)),
        ];
    }
    $out['types'][] = $entry;
}

class Target
{
    public function one($a)
    {
    }

    public function two($a, $b)
    {
    }

    public function oneOrTwo($a, $b = null)
    {
    }

    public function variadic($a, ...$rest)
    {
    }

    private function priv()
    {
    }

    protected function prot()
    {
    }

    public static function stat()
    {
        return 'static';
    }
}

class Props
{
    public int $int;
    public ?string $nullable = null;
    public $untyped;
    public readonly int $readonly;
    private $private = 'private';
    protected $protected = 'protected';
    public private(set) int $privateSet = 1;
    public protected(set) int $protectedSet = 1;
    public int $virtual { get => 1; }
    public int $hooked { set => $this->int = $value; }
}

#[\AllowDynamicProperties]
class Dynamic
{
}

class Magic
{
    public array $calls = [];
    private $hidden = 'hidden';

    public function __get($name)
    {
        $this->calls[] = ['__get', $name];

        return 'magic '.$name;
    }

    public function __set($name, $value)
    {
        $this->calls[] = ['__set', $name, $value];
    }
}

class MagicUnset
{
    public array $calls = [];
    public string $unset;
    public int $wrong;
    public string $never;

    public function __construct()
    {
        unset($this->unset, $this->wrong);
    }

    public function __get($name)
    {
        $this->calls[] = ['__get', $name];

        return 'wrong' === $name ? [1] : 42;
    }
}

$cases = [
    'too few arguments, exactly 1' => static fn () => (new Target())->one(),
    'too few arguments, exactly 2' => static fn () => (new Target())->two(1),
    'too few arguments, at least 1' => static fn () => (new Target())->oneOrTwo(),
    'too few arguments, variadic' => static fn () => (new Target())->variadic(),
    'extra arguments' => static fn () => (new Target())->one(1, 2, 3),
    'private method' => static fn () => (new Target())->priv(),
    'protected method' => static fn () => (new Target())->prot(),
    'undefined method' => static fn () => (new Target())->nope(),
    'static method on an instance' => static fn () => (new Target())->stat(),
    'read uninitialized typed property' => static fn () => (new Props())->int,
    'read uninitialized untyped property' => static fn () => (new Props())->untyped,
    'read uninitialized readonly property' => static fn () => (new Props())->readonly,
    'read private property' => static fn () => (new Props())->private,
    'read protected property' => static fn () => (new Props())->protected,
    'read undefined property' => static fn () => (new Props())->nope,
    'read virtual property' => static fn () => (new Props())->virtual,
    'read private(set) property' => static fn () => (new Props())->privateSet,
    'write readonly property' => static function () {
        $o = new Props();
        $o->readonly = 1;
    },
    'write private property' => static function () {
        $o = new Props();
        $o->private = 1;
    },
    'write protected property' => static function () {
        $o = new Props();
        $o->protected = 1;
    },
    'write private(set) property' => static function () {
        $o = new Props();
        $o->privateSet = 2;
    },
    'write protected(set) property' => static function () {
        $o = new Props();
        $o->protectedSet = 2;
    },
    'write virtual property without set hook' => static function () {
        $o = new Props();
        $o->virtual = 2;
    },
    'write property with set hook' => static function () {
        $o = new Props();
        $o->hooked = 2;

        return $o->int;
    },
    'write dynamic property' => static function () {
        $o = new Props();
        $o->nope = 2;

        return $o->nope;
    },
    'write dynamic property, AllowDynamicProperties' => static function () {
        $o = new Dynamic();
        $o->nope = 2;

        return $o->nope;
    },
    'write dynamic property, stdClass' => static function () {
        $o = new \stdClass();
        $o->nope = 2;

        return $o->nope;
    },
    'read private property with __get' => static function () {
        $o = new Magic();
        $value = $o->hidden;

        return [$value, $o->calls];
    },
    'write private property with __set' => static function () {
        $o = new Magic();
        $o->hidden = 'x';

        return $o->calls;
    },
    'read undefined property with __get' => static function () {
        $o = new Magic();
        $value = $o->nope;

        return [$value, $o->calls];
    },
    'read unset typed property with __get' => static function () {
        $o = new MagicUnset();
        $value = $o->unset;

        return [$value, $o->calls];
    },
    'read unset typed property with __get of the wrong type' => static fn () => (new MagicUnset())->wrong,
    'read uninitialized typed property with __get' => static fn () => (new MagicUnset())->never,
    'read unset typed property set again' => static function () {
        $o = new MagicUnset();
        $o->unset = 'again';
        $value = $o->unset;

        return [$value, $o->calls];
    },
    'write undefined property with __set' => static function () {
        $o = new Magic();
        $o->nope = 'x';

        return $o->calls;
    },
    'anonymous class in a message' => static function () {
        $o = new class {
            public int $p;
        };

        return $o->p;
    },
    'anonymous child class in a message' => static function () {
        $o = new class extends Base {
            public function m(int $i)
            {
            }
        };

        return $o->m('x');
    },
    'get_debug_type of an anonymous class' => static fn () => [
        get_debug_type(new class {}),
        get_debug_type(new class extends Base {}),
        get_debug_type(new class extends \stdClass {}),
        get_debug_type(new class implements \Countable {
            public function count(): int
            {
                return 0;
            }
        }),
    ],
];
foreach ($cases as $name => $case) {
    $out['cases'][] = ['name' => $name, 'result' => attempt($case)];
}

echo json_encode($out, \JSON_UNESCAPED_SLASHES | \JSON_THROW_ON_ERROR), "\n";
