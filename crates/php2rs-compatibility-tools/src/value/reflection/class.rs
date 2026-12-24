//! What `ReflectionClass`, `ReflectionMethod`, `ReflectionParameter` and
//! `ReflectionProperty` tell about a class: its parents and interfaces,
//! its methods with their parameters and return types, and its
//! properties with their visibility, type and hooks.
//!
//! A Rust type that stands for a PHP class describes it once, as a
//! [`ClassInfo`] (usually in a `LazyLock`), and returns it from
//! [`crate::value::PhpObject::class_info`].
//!
//! Upstream: none

use std::iter;

use crate::value::reflection::types::Type;
use crate::value::value::Value;

/// `public`, `protected` or `private`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    Public,
    Protected,
    Private,
}

impl Visibility {
    /// The keyword, as PHP's messages write it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Protected => "protected",
            Self::Private => "private",
        }
    }
}

/// Whether a method or property is declared `static`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Binding {
    #[default]
    Instance,
    Static,
}

/// How a parameter takes its argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ParameterKind {
    /// A required parameter.
    #[default]
    Required,
    /// A parameter with a default value.
    Optional,
    /// `...$rest`.
    Variadic,
}

/// A declared parameter (`ReflectionParameter`).
#[derive(Debug, Clone, PartialEq)]
pub struct ParameterInfo {
    pub name: String,
    pub ty: Option<Type>,
    pub kind: ParameterKind,
    /// The default value of an optional parameter, when known.
    pub default: Option<Value>,
}

impl ParameterInfo {
    /// A required parameter without a type.
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            ty: None,
            kind: ParameterKind::Required,
            default: None,
        }
    }

    /// The parameter with the declared type `ty` (see [`Type::parse`]).
    ///
    /// # Panics
    ///
    /// When `ty` is not a type declaration: class descriptions are written
    /// in source, so this is a programming error.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "class descriptions are constants written in source"
    )]
    pub fn typed(mut self, ty: &str) -> Self {
        self.ty = Some(Type::parse(ty).expect("a valid type declaration"));
        self
    }

    /// The parameter as an optional one with the default `default`.
    #[must_use]
    pub fn optional(mut self, default: Value) -> Self {
        self.kind = ParameterKind::Optional;
        self.default = Some(default);
        self
    }

    /// The parameter as `...$name`.
    #[must_use]
    pub const fn variadic(mut self) -> Self {
        self.kind = ParameterKind::Variadic;
        self
    }
}

/// A method (`ReflectionMethod`).
#[derive(Debug, Clone, PartialEq)]
pub struct MethodInfo {
    pub name: String,
    /// The class that declares it.
    pub class: String,
    pub visibility: Visibility,
    pub binding: Binding,
    pub parameters: Vec<ParameterInfo>,
    pub return_type: Option<Type>,
    /// `function &name()`.
    pub returns_reference: bool,
}

impl MethodInfo {
    /// A public instance method without parameters or return type.
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            class: String::new(),
            visibility: Visibility::Public,
            binding: Binding::Instance,
            parameters: Vec::new(),
            return_type: None,
            returns_reference: false,
        }
    }

    #[must_use]
    pub const fn visibility(mut self, visibility: Visibility) -> Self {
        self.visibility = visibility;
        self
    }

    #[must_use]
    pub const fn static_(mut self) -> Self {
        self.binding = Binding::Static;
        self
    }

    #[must_use]
    pub fn parameter(mut self, parameter: ParameterInfo) -> Self {
        self.parameters.push(parameter);
        self
    }

    /// The declared return type (see [`Type::parse`]).
    ///
    /// # Panics
    ///
    /// When `ty` is not a type declaration (a programming error).
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "class descriptions are constants written in source"
    )]
    pub fn returns(mut self, ty: &str) -> Self {
        self.return_type = Some(Type::parse(ty).expect("a valid type declaration"));
        self
    }

    #[must_use]
    pub const fn by_reference(mut self) -> Self {
        self.returns_reference = true;
        self
    }

    pub fn is_public(&self) -> bool {
        self.visibility == Visibility::Public
    }

    pub fn is_static(&self) -> bool {
        self.binding == Binding::Static
    }

    /// `getNumberOfParameters()`.
    pub const fn number_of_parameters(&self) -> usize {
        self.parameters.len()
    }

    /// `getNumberOfRequiredParameters()`: up to the last required
    /// parameter (an optional one before it counts as required).
    pub fn number_of_required_parameters(&self) -> usize {
        self.parameters
            .iter()
            .rposition(|p| p.kind == ParameterKind::Required)
            .map_or(0, |last| last + 1)
    }
}

/// What a property is beyond its visibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PropertyKind {
    /// A plain instance property.
    #[default]
    Instance,
    Static,
    /// `readonly`.
    Readonly,
    /// A virtual property (PHP 8.4 hooks without a backing value).
    Virtual,
}

/// The hooks a property declares (PHP 8.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Hooks {
    #[default]
    None,
    Get,
    Set,
    GetAndSet,
}

impl Hooks {
    pub const fn has_get(self) -> bool {
        matches!(self, Self::Get | Self::GetAndSet)
    }

    pub const fn has_set(self) -> bool {
        matches!(self, Self::Set | Self::GetAndSet)
    }
}

/// A declared property (`ReflectionProperty`).
#[derive(Debug, Clone, PartialEq)]
pub struct PropertyInfo {
    pub name: String,
    /// The class that declares it.
    pub class: String,
    pub visibility: Visibility,
    /// The `private(set)` or `protected(set)` visibility, when declared.
    pub set_visibility: Option<Visibility>,
    pub kind: PropertyKind,
    pub hooks: Hooks,
    pub ty: Option<Type>,
    /// The default value; `None` for a typed property without one (it
    /// starts uninitialized) and for an untyped one (it starts `null`).
    pub default: Option<Value>,
}

impl PropertyInfo {
    /// A public untyped instance property.
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            class: String::new(),
            visibility: Visibility::Public,
            set_visibility: None,
            kind: PropertyKind::Instance,
            hooks: Hooks::None,
            ty: None,
            default: None,
        }
    }

    #[must_use]
    pub const fn visibility(mut self, visibility: Visibility) -> Self {
        self.visibility = visibility;
        self
    }

    /// `private(set)` or `protected(set)`.
    #[must_use]
    pub const fn set_visibility(mut self, visibility: Visibility) -> Self {
        self.set_visibility = Some(visibility);
        self
    }

    #[must_use]
    pub const fn kind(mut self, kind: PropertyKind) -> Self {
        self.kind = kind;
        self
    }

    #[must_use]
    pub const fn hooks(mut self, hooks: Hooks) -> Self {
        self.hooks = hooks;
        self
    }

    /// The declared type (see [`Type::parse`]).
    ///
    /// # Panics
    ///
    /// When `ty` is not a type declaration (a programming error).
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "class descriptions are constants written in source"
    )]
    pub fn typed(mut self, ty: &str) -> Self {
        self.ty = Some(Type::parse(ty).expect("a valid type declaration"));
        self
    }

    #[must_use]
    pub fn default_value(mut self, value: Value) -> Self {
        self.default = Some(value);
        self
    }

    pub fn is_public(&self) -> bool {
        self.visibility == Visibility::Public
    }

    pub fn is_static(&self) -> bool {
        self.kind == PropertyKind::Static
    }

    pub fn is_readonly(&self) -> bool {
        self.kind == PropertyKind::Readonly
    }

    pub fn is_virtual(&self) -> bool {
        self.kind == PropertyKind::Virtual
    }

    /// `isPrivateSet()`.
    pub fn is_private_set(&self) -> bool {
        self.set_visibility == Some(Visibility::Private)
    }

    /// `isProtectedSet()`: declared `protected(set)`, or `readonly`
    /// without a set visibility (PHP 8.4 makes it `protected(set)`).
    pub fn is_protected_set(&self) -> bool {
        self.set_visibility == Some(Visibility::Protected)
            || (self.set_visibility.is_none() && self.is_readonly() && self.is_public())
    }

    /// The value the property holds in a new object: its default, `null`
    /// for an untyped property, `None` (uninitialized) for a typed one
    /// without a default and for a virtual one.
    pub fn initial_value(&self) -> Option<Value> {
        if self.is_virtual() || self.is_static() {
            return None;
        }
        match (&self.default, &self.ty) {
            (Some(value), _) => Some(value.clone()),
            (None, None) => Some(Value::Null),
            (None, Some(_)) => None,
        }
    }
}

/// Whether objects of a class may get properties it does not declare
/// without a deprecation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DynamicProperties {
    /// PHP 8.2+: allowed, with "Creation of dynamic property ... is
    /// deprecated".
    #[default]
    Deprecated,
    /// `#[\AllowDynamicProperties]` on the class or a user parent class.
    Attribute,
    /// An internal class that allows them: `stdClass` and its subclasses.
    Internal,
}

impl DynamicProperties {
    /// Whether a dynamic property is created without a deprecation.
    pub const fn allowed(self) -> bool {
        !matches!(self, Self::Deprecated)
    }
}

/// A class (`ReflectionClass`): its name, parents, interfaces, and the
/// methods and properties `getMethods()` and `getProperties()` list
/// (inherited ones included; a parent's private property is not).
#[derive(Debug, Clone, PartialEq)]
pub struct ClassInfo {
    /// The class name. An anonymous class is named
    /// `Parent@anonymous\0...` (or `class@anonymous\0...`), as PHP names
    /// it; messages and `get_debug_type()` stop at the NUL byte.
    pub name: String,
    /// The parent classes, nearest first.
    pub parents: Vec<String>,
    /// Every interface the class implements, inherited ones included.
    pub interfaces: Vec<String>,
    pub methods: Vec<MethodInfo>,
    pub properties: Vec<PropertyInfo>,
    /// The parents' private properties, which the class does not list but
    /// its objects hold (`new ReflectionProperty($parent, $name)` finds
    /// them).
    pub parent_private_properties: Vec<PropertyInfo>,
    pub dynamic_properties: DynamicProperties,
    /// `isInternal()`: a class PHP itself defines.
    pub internal: bool,
}

impl ClassInfo {
    /// A user class without parents, methods or properties.
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            parents: Vec::new(),
            interfaces: Vec::new(),
            methods: Vec::new(),
            properties: Vec::new(),
            parent_private_properties: Vec::new(),
            dynamic_properties: DynamicProperties::Deprecated,
            internal: false,
        }
    }

    /// The class as a child of `parent`: it inherits the parent's
    /// parents, interfaces, methods and non-private properties.
    #[must_use]
    pub fn extends(mut self, parent: &Self) -> Self {
        self.parents = iter::once(parent.name.clone())
            .chain(parent.parents.iter().cloned())
            .collect();
        for interface in &parent.interfaces {
            if !self.interfaces.contains(interface) {
                self.interfaces.push(interface.clone());
            }
        }
        for method in &parent.methods {
            if self.get_method(&method.name).is_none() {
                self.methods.push(method.clone());
            }
        }
        for property in &parent.properties {
            if property.visibility == Visibility::Private {
                self.parent_private_properties.push(property.clone());
            } else if self.get_property(&property.name).is_none() {
                self.properties.push(property.clone());
            }
        }
        self.parent_private_properties
            .extend(parent.parent_private_properties.iter().cloned());
        if parent.dynamic_properties.allowed() {
            self.dynamic_properties = parent.dynamic_properties;
        }
        self
    }

    /// The class as a child of a parent described only by name (an
    /// internal class such as `stdClass` or `Exception`).
    #[must_use]
    pub fn extends_name(mut self, parent: &str) -> Self {
        self.parents.insert(0, parent.to_owned());
        if parent.eq_ignore_ascii_case("stdClass")
            && self.dynamic_properties == DynamicProperties::Deprecated
        {
            self.dynamic_properties = DynamicProperties::Internal;
        }
        self
    }

    #[must_use]
    pub fn implements(mut self, interface: &str) -> Self {
        self.interfaces.push(interface.to_owned());
        self
    }

    /// Declares `method` in this class (it replaces an inherited one).
    #[must_use]
    pub fn method(mut self, method: MethodInfo) -> Self {
        let mut method = method;
        method.class.clone_from(&self.name);
        self.methods
            .retain(|m| !m.name.eq_ignore_ascii_case(&method.name));
        self.methods.push(method);
        self
    }

    /// Declares `property` in this class (it replaces an inherited one).
    #[must_use]
    pub fn property(mut self, property: PropertyInfo) -> Self {
        let mut property = property;
        property.class.clone_from(&self.name);
        self.properties.retain(|p| p.name != property.name);
        self.properties.push(property);
        self
    }

    /// `#[\AllowDynamicProperties]`.
    #[must_use]
    pub const fn allow_dynamic_properties(mut self) -> Self {
        self.dynamic_properties = DynamicProperties::Attribute;
        self
    }

    #[must_use]
    pub const fn internal(mut self) -> Self {
        self.internal = true;
        self
    }

    /// `getMethod($name)`: names match without case.
    pub fn get_method(&self, name: &str) -> Option<&MethodInfo> {
        self.methods
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case(name))
    }

    /// `hasMethod($name)`.
    pub fn has_method(&self, name: &str) -> bool {
        self.get_method(name).is_some()
    }

    /// `getProperty($name)`: names match with case.
    pub fn get_property(&self, name: &str) -> Option<&PropertyInfo> {
        self.properties.iter().find(|p| p.name == name)
    }

    /// `new ReflectionProperty($class, $name)` for `class`, this class or
    /// one of its parents: the property `class` declares or inherits.
    pub fn declared_property(&self, class: &str, name: &str) -> Option<&PropertyInfo> {
        let class = class.trim_start_matches('\\');
        if self.name.eq_ignore_ascii_case(class) {
            return self.get_property(name);
        }
        self.parent_private_properties
            .iter()
            .chain(&self.properties)
            .find(|p| p.name == name && p.class.eq_ignore_ascii_case(class))
            .or_else(|| {
                self.properties
                    .iter()
                    .find(|p| p.name == name && p.visibility != Visibility::Private)
            })
    }

    /// `hasProperty($name)` for a declared property.
    pub fn has_property(&self, name: &str) -> bool {
        self.get_property(name).is_some()
    }

    /// `getConstructor()`.
    pub fn constructor(&self) -> Option<&MethodInfo> {
        self.get_method("__construct")
    }

    /// The class name as messages show it: an anonymous class's name
    /// stops at the NUL byte.
    pub fn display_name(&self) -> &str {
        display_class_name(&self.name)
    }

    /// `is_a($this->name, $class, true)`: the class itself, a parent or
    /// an interface (names match without case).
    pub fn is_a(&self, class: &str) -> bool {
        let class = class.trim_start_matches('\\');
        self.name.eq_ignore_ascii_case(class)
            || self.parents.iter().any(|p| p.eq_ignore_ascii_case(class))
            || self
                .interfaces
                .iter()
                .any(|i| i.eq_ignore_ascii_case(class))
    }

    /// Whether this is an anonymous class.
    pub fn is_anonymous(&self) -> bool {
        self.name.contains("@anonymous")
    }

    /// The parent class name, if any.
    pub fn parent(&self) -> Option<&str> {
        self.parents.first().map(String::as_str)
    }

    /// Whether the class or a parent is `stdClass`.
    pub fn is_std_class(&self) -> bool {
        self.is_a("stdClass")
    }
}

/// A class name as PHP's messages show it: up to a NUL byte (an anonymous
/// class's name goes on with its file and position after one).
pub fn display_class_name(name: &str) -> &str {
    name.split('\0').next().unwrap_or(name)
}
