<?php
// Reading a property as Twig's getAttribute() does:
// isset($object->$name) ? $object->$name : null, for magic __isset() and
// __get() that answer or throw. The outcome is the value read, null when
// the property is not set, or the exception thrown.
final class Magic
{
    public $declared = 'declared';
    public $nothing = null;
    private array $data = ['magic' => 'magic', 'null' => null];

    public function __isset($name): bool
    {
        return array_key_exists($name, $this->data);
    }

    public function __get($name)
    {
        return $this->data[$name] ?? null;
    }
}

final class IssetThrows
{
    public function __isset($name): bool
    {
        throw new Exception('Hey! Don\'t try to isset me!');
    }
}

final class GetThrows
{
    public function __isset($name): bool
    {
        return true;
    }

    public function __get($name)
    {
        throw new LogicException(sprintf('No "%s" here.', $name));
    }
}

$cases = [];
foreach (['Magic' => new Magic(), 'IssetThrows' => new IssetThrows(), 'GetThrows' => new GetThrows()] as $class => $object) {
    foreach (['declared', 'nothing', 'magic', 'null', 'missing'] as $name) {
        try {
            $outcome = ['set', isset($object->$name), isset($object->$name) ? $object->$name : null];
        } catch (Throwable $e) {
            $outcome = ['thrown', $e::class, $e->getMessage()];
        }
        $cases[] = [$class, $name, $outcome];
    }
}
echo json_encode($cases, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES), "\n";
