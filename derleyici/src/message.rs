//! Bütün iletiler, iki dilde. Derleyici kod ve değerleri verir, metin istenen dilde sonradan kurulur.
//! Türkçe anahtar sözcükler İngilizce metinde de ters tırnak içinde aynen geçer.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    #[default]
    Tr,
    En,
}

macro_rules! messages {
    ($($code:ident: $tr:literal, $en:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Code {
            $($code,)*
        }

        impl Code {
            pub const ALL: &[Code] = &[$(Code::$code,)*];

            pub fn template(self, lang: Lang) -> &'static str {
                match (self, lang) {
                    $((Code::$code, Lang::Tr) => $tr, (Code::$code, Lang::En) => $en,)*
                }
            }
        }
    };
}

/// İletiye giren değer: düz yazı ya da kendisi de çevrilen bir ileti.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arg {
    Plain(String),
    Message(Message),
}

impl<T: std::fmt::Display> From<T> for Arg {
    fn from(value: T) -> Arg {
        Arg::Plain(value.to_string())
    }
}

impl From<Message> for Arg {
    fn from(message: Message) -> Arg {
        Arg::Message(message)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub code: Code,
    pub args: Vec<Arg>,
}

impl Message {
    /// Kalıptaki `{0}`, `{1}` yerlerine değerleri koyar. Öteki ayraçlar olduğu gibi kalır.
    pub fn text(&self, lang: Lang) -> String {
        let mut rest = self.code.template(lang);
        let mut out = String::new();
        while let Some(at) = rest.find('{') {
            out.push_str(&rest[..at]);
            let tail = &rest[at..];
            let value = tail
                .get(1..3)
                .and_then(|slot| slot.strip_suffix('}'))
                .and_then(|digit| digit.parse::<usize>().ok())
                .and_then(|i| self.args.get(i));
            match value {
                Some(Arg::Plain(value)) => out.push_str(value),
                Some(Arg::Message(message)) => out.push_str(&message.text(lang)),
                None => out.push('{'),
            }
            rest = &tail[if value.is_some() { 3 } else { 1 }..];
        }
        out + rest
    }
}

macro_rules! msg {
    ($code:expr $(, $arg:expr)* $(,)?) => {
        $crate::message::Message { code: $code, args: vec![$($crate::message::Arg::from($arg)),*] }
    };
}
pub(crate) use msg;

/// Hazır işlevlerin `dur` iletileri derlenmiş modülün içinde Türkçedir. Programın kendi `dur` iletisi olduğu gibi kalır.
pub fn stopped(message: &str, lang: Lang) -> String {
    let known = [Code::StopRandomLimit, Code::StopOneLetter].into_iter().find(|code| code.template(Lang::Tr) == message);
    known.map_or_else(|| message.to_string(), |code| code.template(lang).to_string())
}

impl Code {
    /// Derleyici dışındaki parçaların (çalıştırıcı, komut satırı) iletileri için.
    pub fn with(self, args: &[&str], lang: Lang) -> String {
        Message { code: self, args: args.iter().map(Arg::from).collect() }.text(lang)
    }
}

messages! {
    NameUnderscore:
        r#"Ad `_` ile başlayamaz."#,
        r#"A name cannot start with `_`."#;
    NoSemicolon:
        r#"Deyimler satır sonuyla biter, `;` gerekmez."#,
        r#"Statements end at the end of the line; `;` is not needed."#;
    UseNot:
        r#"Olumsuzluk `değil` ile yazılır."#,
        r#"Negation is written with `değil`."#;
    UseAnd:
        r#"`ve` kullan."#,
        r#"Use `ve`."#;
    UseOr:
        r#"`veya` kullan."#,
        r#"Use `veya`."#;
    UseQuotes:
        r#"Metinler " işaretiyle yazılır."#,
        r#"Text is written between " marks."#;
    BadCharacter:
        r#"`{0}` burada kullanılamaz."#,
        r#"`{0}` cannot be used here."#;
    LetterInNumber:
        r#"Sayının içinde harf var."#,
        r#"There is a letter inside the number."#;
    IntTooBig:
        r#"Bu sayı `tam` türüne sığmıyor."#,
        r#"This number does not fit in the `tam` (integer) type."#;
    OpenText:
        r#"Metin kapanmamış, sonuna " koy."#,
        r#"The text is not closed; add " at the end."#;
    BadEscape:
        r#"Böyle bir kaçış yok. Olanlar: \n \t \\ \" \{ \}"#,
        r#"No such escape. The valid ones are \n \t \\ \" \{ \}"#;
    OpenBraceInText:
        r#"Metnin içindeki `{` kapanmamış."#,
        r#"The `{` inside the text is not closed."#;
    EscapeBrace:
        r#"Ayracın kendisini yazmak için \{ kullan."#,
        r#"To write the brace itself, use \{."#;
    FoundEnd:
        r#"dosya bitti"#,
        r#"the file ended"#;
    Found:
        r#"`{0}` geldi"#,
        r#"found `{0}`"#;
    FoundNumber:
        r#"sayı geldi"#,
        r#"found a number"#;
    FoundText:
        r#"metin geldi"#,
        r#"found a text"#;
    Expected:
        r#"{0} bekleniyordu, {1}."#,
        r#"Expected {0}, but {1}."#;
    LowerName:
        r#"{0} küçük harfle başlamalı."#,
        r#"{0} must start with a lowercase letter."#;
    LowerNameHint:
        r#"Büyük harfle başlayan adlar yapı ve çeşitler içindir. `{0}` yaz."#,
        r#"Names starting with a capital are for structs (`yapı`) and enums (`çeşit`). Write `{0}`."#;
    UpperName:
        r#"{0} büyük harfle başlamalı."#,
        r#"{0} must start with a capital letter."#;
    OpenBracket:
        r#"Bu ayraç kapanmamış, `{0}` eksik."#,
        r#"This bracket is not closed: `{0}` is missing."#;
    CommaOr:
        r#"`,` ya da `{0}`"#,
        r#"`,` or `{0}`"#;
    TooNested:
        r#"İfade çok fazla iç içe."#,
        r#"The expression is nested too deeply."#;
    NotUnderstood:
        r#"`{0}` burada anlaşılmadı."#,
        r#"`{0}` is not understood here."#;
    DidYouMean:
        r#"`{0}` mi demek istedin?"#,
        r#"Did you mean `{0}`?"#;
    CompareWithEq:
        r#"Karşılaştırma `==` ile yazılır."#,
        r#"Comparison is written `==`."#;
    BadAssign:
        r#"`=` burada kullanılamaz."#,
        r#"`=` cannot be used here."#;
    NeedNewline:
        r#"Satır sonu bekleniyordu."#,
        r#"Expected the line to end here."#;
    CallWithParens:
        r#"İşlev parantezle çağrılır: {0}(...)"#,
        r#"Call a function with parentheses: {0}(...)"#;
    WantNewline:
        r#"Satır sonu"#,
        r#"the end of the line"#;
    WantTypeName:
        r#"Tür adı"#,
        r#"A type name"#;
    WantName:
        r#"Ad"#,
        r#"A name"#;
    WantFunctionName:
        r#"İşlev adı"#,
        r#"A function name"#;
    WantStructName:
        r#"Yapı adı"#,
        r#"A struct name"#;
    WantEnumName:
        r#"Çeşit adı"#,
        r#"An enum name"#;
    WantVariantName:
        r#"Durum adı"#,
        r#"A variant name"#;
    WantType:
        r#"Tür"#,
        r#"a type"#;
    WantVariableName:
        r#"Değişken adı"#,
        r#"A variable name"#;
    WantParameterName:
        r#"Parametre adı"#,
        r#"A parameter name"#;
    WantExpression:
        r#"İfade"#,
        r#"an expression"#;
    WantMember:
        r#"Alan ya da işlev adı"#,
        r#"A field or function name"#;
    WantFieldName:
        r#"Alan adı"#,
        r#"A field name"#;
    WantNumber:
        r#"Sayı"#,
        r#"a number"#;
    WantPattern:
        r#"Kalıp"#,
        r#"a pattern"#;
    WantCommaOrNewline:
        r#"`,` ya da satır sonu"#,
        r#"`,` or the end of the line"#;
    WantIn:
        r#"`içinde`"#,
        r#"`içinde`"#;
    WantFunctionKeyword:
        r#"`işlev`"#,
        r#"`işlev`"#;
    WantCloseBrace:
        r#"`}`"#,
        r#"`}`"#;
    MissingType:
        r#"`{0}` için tür yazılmamış."#,
        r#"`{0}` has no type written."#;
    Example:
        r#"Örneğin: {0}"#,
        r#"For example: {0}"#;
    BraceGotAssign:
        r#"`{` bekleniyordu, `=` geldi."#,
        r#"Expected `{`, but found `=`."#;
    OpenBrace:
        r#"Bu `{` kapanmamış."#,
        r#"This `{` is not closed."#;
    TopLevelOnly:
        r#"`{0}` yalnızca dosyanın en üst düzeyinde yazılır."#,
        r#"`{0}` can only be written at the top level of the file."#;
    UseLambda:
        r#"İçeride `sabit f = x -> x * 2` gibi adsız işlev kullan."#,
        r#"Inside a block, use an anonymous function such as `sabit f = x -> x * 2`."#;
    NeedsValue:
        r#"`{0}` bir değerle başlamalı."#,
        r#"`{0}` must start with a value."#;
    ChainedCompare:
        r#"Karşılaştırmalar art arda yazılamaz."#,
        r#"Comparisons cannot be chained."#;
    SplitWithAnd:
        r#"`ve` ile ayır: a < b ve b < c"#,
        r#"Split them with `ve`: a < b ve b < c"#;
    TextPatternBrace:
        r#"Kalıptaki metnin içinde `{...}` olamaz."#,
        r#"A text pattern cannot contain `{...}`."#;
    FloatPattern:
        r#"Kesirli sayı kalıp olamaz."#,
        r#"A decimal number cannot be a pattern."#;
    UseIf:
        r#"Karşılaştırmak için `eğer` kullan."#,
        r#"Use `eğer` to compare."#;
    MaybeMissing:
        r#"Değer olmayabilir. `seç` ile bak ya da `.yoksa(...)` ile yedek ver."#,
        r#"The value may be missing. Check it with `seç`, or give a fallback with `.yoksa(...)`."#;
    DuplicateField:
        r#"`{0}` alanı iki kez yazılmış."#,
        r#"The field `{0}` is written twice."#;
    NameTaken:
        r#"`{0}` adı zaten kullanılıyor."#,
        r#"The name `{0}` is already used."#;
    EnumNeedsVariant:
        r#"Çeşidin en az bir durumu olmalı."#,
        r#"An enum (`çeşit`) needs at least one variant."#;
    SameName:
        r#"Aynı adlı işlevler ancak ilk parametreleri farklı türdeyse bir arada olabilir."#,
        r#"Functions can share a name only if their first parameters have different types."#;
    FunctionExists:
        r#"`{0}` işlevi zaten var."#,
        r#"The function `{0}` already exists."#;
    UnknownType:
        r#"`{0}` diye bir tür yok."#,
        r#"There is no type named `{0}`."#;
    NoTypeArgs:
        r#"`{0}` tür parametresi almaz."#,
        r#"`{0}` takes no type parameters."#;
    TypeArgCount:
        r#"`{0}` {1} tür parametresi ister, {2} verilmiş."#,
        r#"`{0}` needs {1} type parameter(s), {2} given."#;
    NothingOnlyResult:
        r#"`hiç` yalnızca bir işlev türünün sonucu olabilir."#,
        r#"`hiç` can only be the result of a function type."#;
    TypeMismatch:
        r#"`{0}` bekleniyordu, `{1}` geldi."#,
        r#"Expected `{0}`, found `{1}`."#;
    ToFloat:
        r#"Kesire çevirmek için `kesir(...)` kullan."#,
        r#"Use `kesir(...)` to convert to a decimal."#;
    ToInt:
        r#"Tam sayıya çevirmek için `tam(...)` kullan, ondalık kısım atılır."#,
        r#"Use `tam(...)` to convert to an integer; the fraction is dropped."#;
    ToText:
        r#"Metne çevirmek için `metin(...)` ya da "{...}" kullan."#,
        r#"Use `metin(...)` or "{...}" to convert to text."#;
    BlockNeedsValue:
        r#"Değer vermesi gereken bloğun son satırı bir ifade olmalı, `eğer` ise `değilse` ile bitmeli."#,
        r#"The last line of a block that gives a value must be an expression; an `eğer` must end with `değilse`."#;
    DuplicateParameter:
        r#"`{0}` parametresi iki kez yazılmış."#,
        r#"The parameter `{0}` is written twice."#;
    MissingReturn:
        r#"İşlev `{0}` döndürmeli ama sonuna gelince değer yok."#,
        r#"The function must return `{0}`, but it reaches the end without a value."#;
    WriteReturn:
        r#"Son satıra değeri yaz ya da `dön` kullan."#,
        r#"Write the value on the last line or use `dön`."#;
    Unreachable:
        r#"Buraya hiç gelinmez, önceki satır bloktan çıkıyor."#,
        r#"This is never reached: the line above leaves the block."#;
    NoValueForVariable:
        r#"Bu ifadenin değeri yok, değişkene konamaz."#,
        r#"This expression has no value, so it cannot go into a variable."#;
    AlreadyDefined:
        r#"`{0}` bu blokta zaten tanımlı."#,
        r#"`{0}` is already defined in this block."#;
    AssignPlain:
        r#"Yeni değer vermek için başına bir şey yazmadan `=` kullan."#,
        r#"To give a new value, use `=` with nothing in front."#;
    ReturnsNothing:
        r#"Bu işlev değer döndürmüyor."#,
        r#"This function does not return a value."#;
    WriteArrow:
        r#"Döndürecekse parantezden sonra `-> tür` yaz."#,
        r#"If it should, write `-> type` after the parentheses."#;
    ReturnNeedsValue:
        r#"`dön` bir değer ister, işlev `{0}` döndürüyor."#,
        r#"`dön` needs a value: the function returns `{0}`."#;
    OnlyInLoop:
        r#"`{0}` yalnızca döngü içinde kullanılır."#,
        r#"`{0}` can only be used inside a loop."#;
    UnusedResult:
        r#"Bu ifadenin sonucu kullanılmıyor."#,
        r#"The result of this expression is not used."#;
    SingleAssign:
        r#"Değer vermek için tek `=` yaz."#,
        r#"To assign, write a single `=`."#;
    NotIterable:
        r#"`{0}` üzerinde dolaşılamaz."#,
        r#"Cannot loop over `{0}`."#;
    UseRange:
        r#"Sayılar için aralık yaz: her i içinde 0..n"#,
        r#"For numbers, write a range: `her i içinde 0..n`"#;
    MustBeIterable:
        r#"Liste, metin ya da aralık olmalı."#,
        r#"It must be a list, a text or a range."#;
    Undefined:
        r#"`{0}` tanımlı değil."#,
        r#"`{0}` is not defined."#;
    NewVariable:
        r#"Yeni değişken böyle başlar: değişken {0} = ..."#,
        r#"A new variable starts like this: `değişken {0} = ...`"#;
    Immutable:
        r#"`{0}` değiştirilemez."#,
        r#"`{0}` cannot be changed."#;
    MakeMutable:
        r#"Değişecekse `değişken {0}` diye tanımla."#,
        r#"If it should change, define it as `değişken {0}`."#;
    TextImmutable:
        r#"Metnin harfleri değiştirilemez."#,
        r#"The letters of a text cannot be changed."#;
    MakeNewText:
        r#"Yeni bir metin oluştur."#,
        r#"Build a new text instead."#;
    NotAssignable:
        r#"Buna değer verilemez."#,
        r#"A value cannot be assigned to this."#;
    NoNegation:
        r#"`{0}` türünün eksisi olmaz."#,
        r#"`{0}` cannot be negated."#;
    NoIndex:
        r#"`{0}` türünde `[...]` kullanılamaz."#,
        r#"`[...]` cannot be used on `{0}`."#;
    UseMapGet:
        r#"Sözlükten okumak için `.al(anahtar)` kullan."#,
        r#"To read from a map, use `.al(anahtar)`."#;
    Ambiguous:
        r#"Birden çok `{0}` var, hangisi olduğu belli değil."#,
        r#"There is more than one `{0}`; it is unclear which one is meant."#;
    WrapInLambda:
        r#"Adsız işlev yaz: x -> {0}(x)"#,
        r#"Write an anonymous function: `x -> {0}(x)`"#;
    PassAsParameter:
        r#"Dosyanın üstündeki değişkenler işlevlerin içinden görünmez, parametre olarak ver."#,
        r#"Variables at the top of the file are not visible inside functions; pass them as parameters."#;
    NotCallable:
        r#"`{0}` çağrılamaz, işlev değil."#,
        r#"`{0}` cannot be called: it is not a function."#;
    ArgCount:
        r#"{0} {1} değer ister, {2} verilmiş."#,
        r#"{0} needs {1} value(s), {2} given."#;
    TheFunction:
        r#"İşlev"#,
        r#"The function"#;
    UnknownFirstType:
        r#"`{0}` için ilk değerin türü belli değil."#,
        r#"The type of the first value for `{0}` is unknown."#;
    WrongFirstType:
        r#"`{0}`, `{1}` türüyle çalışmaz."#,
        r#"`{0}` does not work with `{1}`."#;
    NeedsOneValue:
        r#"`{0}` en az bir değer ister."#,
        r#"`{0}` needs at least one value."#;
    WorksWith:
        r#"Çalıştığı türler: {0}"#,
        r#"It works with: {0}"#;
    UnknownHere:
        r#"Bu değerin türü burada belli değil."#,
        r#"The type of this value is not known here."#;
    WriteParameterType:
        r#"Parametrenin türünü yaz: (x: tam) -> ..."#,
        r#"Write the type of the parameter: `(x: tam) -> ...`"#;
    NoMember:
        r#"`{0}` içinde `{1}` yok."#,
        r#"`{0}` has no `{1}`."#;
    IsAFunction:
        r#"`{0}` bir işlev."#,
        r#"`{0}` is a function."#;
    AddParens:
        r#"Çağırmak için parantez koy: .{0}()"#,
        r#"To call it, add parentheses: .{0}()"#;
    TypeHasNo:
        r#"`{0}` türünde `{1}` yok."#,
        r#"The type `{0}` has no `{1}`."#;
    VariantNoValues:
        r#"`{0}` değer almaz, parantezsiz yazılır."#,
        r#"`{0}` takes no values; write it without parentheses."#;
    VariantValueCount:
        r#"`{0}` {1} değer ister, {2} verilmiş."#,
        r#"`{0}` needs {1} value(s), {2} given."#;
    VariantUnnamed:
        r#"Çeşit durumlarının değerleri adsız yazılır."#,
        r#"The values of an enum variant are written without names."#;
    UnknownStruct:
        r#"`{0}` diye bir yapı ya da durum yok."#,
        r#"There is no struct or variant named `{0}`."#;
    WriteVariant:
        r#"`{0}` bir çeşit, durumlarından birini yaz: {1}"#,
        r#"`{0}` is an enum; write one of its variants: {1}"#;
    NamedFields:
        r#"Yapının alanları adıyla yazılır."#,
        r#"The fields of a struct are written with their names."#;
    Form:
        r#"{0}"#,
        r#"{0}"#;
    GivenTwice:
        r#"`{0}` iki kez verilmiş."#,
        r#"`{0}` is given twice."#;
    MissingFields:
        r#"`{0}` için eksik alan: {1}"#,
        r#"`{0}` is missing: {1}"#;
    NotComparable:
        r#"`{0}` ile `{1}` karşılaştırılamaz."#,
        r#"`{0}` and `{1}` cannot be compared."#;
    UnknownOperand:
        r#"Bu değerin türü burada belli değil, parametrenin türünü yaz: (x: tam) -> ..."#,
        r#"The type of this value is not known here; write the type of the parameter: `(x: tam) -> ...`"#;
    NoOperator:
        r#"`{0}` türünde `{1}` kullanılamaz."#,
        r#"`{1}` cannot be used on `{0}`."#;
    NoOperatorBetween:
        r#"`{0}` ile `{1}` arasında `{2}` kullanılamaz."#,
        r#"`{2}` cannot be used between `{0}` and `{1}`."#;
    ConvertInt:
        r#"Tam sayıyı `kesir(...)` ile çevir."#,
        r#"Convert the integer with `kesir(...)`."#;
    Interpolate:
        r#"Metnin içine değer koymak için "{...}" yaz."#,
        r#"To put a value inside a text, write "{...}"."#;
    NoFloatModulo:
        r#"Kesirli sayılarda `%` yok."#,
        r#"Decimal numbers have no `%`."#;
    FloatModulo:
        r#"Kalan: x - taban(x / y) * y"#,
        r#"Remainder: `x - taban(x / y) * y`"#;
    NeedsArm:
        r#"`seç` en az bir kol ister."#,
        r#"`seç` needs at least one arm."#;
    TwiceInPattern:
        r#"`{0}` bu kalıpta iki kez geçiyor."#,
        r#"`{0}` appears twice in this pattern."#;
    UnknownVariant:
        r#"`{0}` diye bir durum yok."#,
        r#"There is no variant named `{0}`."#;
    PatternCount:
        r#"`{0}` {1} değer taşır, kalıpta {2} var."#,
        r#"`{0}` holds {1} value(s), the pattern has {2}."#;
    UnknownTypeHere:
        r#"Türü belirlenemedi."#,
        r#"The type could not be worked out."#;
    EmptyListType:
        r#"Boş listenin türünü yaz: değişken liste: [tam] = []"#,
        r#"Write the type of the empty list: `değişken liste: [tam] = []`"#;
    WriteType:
        r#"Türünü yaz: sabit ad: tür = ..."#,
        r#"Write the type: `sabit ad: tür = ...`"#;
    NoValueHere:
        r#"Bu ifadenin değeri yok, burada kullanılamaz."#,
        r#"This expression has no value and cannot be used here."#;
    DeadArm:
        r#"Bu kola hiç gelinmez, öncekiler hepsini karşılıyor."#,
        r#"This arm is never reached: the ones above cover everything."#;
    AddWildcard:
        r#"Kalanlar için `_ -> ...` ekle."#,
        r#"Add `_ -> ...` for the rest."#;
    AddArm:
        r#"`{0} -> ...` ya da `_ -> ...` ekle."#,
        r#"Add `{0} -> ...` or `_ -> ...`."#;
    Uncovered:
        r#"Karşılanmayan durum var: `{0}`"#,
        r#"A case is not handled: `{0}`"#;
    EmptyIndex:
        r#"{0}. öğe istendi ama içi boş."#,
        r#"Item {0} was asked for, but it is empty."#;
    OutOfBounds:
        r#"{0}. öğe istendi, geçerli yerler 0 ile {1} arası."#,
        r#"Item {0} was asked for; valid positions are 0 to {1}."#;
    DivisionByZero:
        r#"Sıfıra bölme."#,
        r#"Division by zero."#;
    Overflow:
        r#"Sonuç `tam` türüne sığmadı."#,
        r#"The result did not fit in the `tam` (integer) type."#;
    EmptyList:
        r#"Boş listeden öğe çıkarılamaz."#,
        r#"Cannot remove an item from an empty list."#;
    FloatToInt:
        r#"Bu kesir `tam` türüne çevrilemez."#,
        r#"This decimal cannot be converted to `tam` (integer)."#;
    NegativeSize:
        r#"{0} uzunluğunda liste olmaz."#,
        r#"There is no list of length {0}."#;
    NotACharacter:
        r#"{0} bir harf kodu değil."#,
        r#"{0} is not a character code."#;
    BadRange:
        r#"{0} ile {1} arası kesilemez, baş sıfırdan küçük ya da sondan büyük olamaz."#,
        r#"Cannot slice from {0} to {1}: the start cannot be below zero or past the end."#;
    RangeTooLong:
        r#"{0}. yere kadar istendi, uzunluk {1}."#,
        r#"Asked for up to position {0}, but the length is {1}."#;
    ErrorWord:
        r#"hata"#,
        r#"error"#;
    TooDeep:
        r#"Özyineleme çok derin, işlev kendini durmadan çağırıyor olabilir."#,
        r#"Recursion is too deep. A function may be calling itself without end."#;
    OutOfMemory:
        r#"Bellek yetmedi."#,
        r#"Out of memory."#;
    OutputFailed:
        r#"Çıktı yazılamadı: {0}"#,
        r#"Could not write the output: {0}"#;
    IoFailed:
        r#"Girdi ya da çıktı hatası: {0}"#,
        r#"Input or output error: {0}"#;
    CompilerBug:
        r#"Derleyici hatası, bildirirsen sevinirim: {0}"#,
        r#"This is a compiler bug, please report it: {0}"#;
    StopRandomLimit:
        r#"rastgele: sınır sıfırdan büyük olmalı"#,
        r#"`rastgele`: the limit must be greater than zero"#;
    StopOneLetter:
        r#"kod: tek harf bekleniyordu"#,
        r#"`kod`: a single letter was expected"#;
    Usage:
        r#"Kullanım:
  hece <dosya.hece>                      çalıştırır
  hece denetle <dosya.hece>              yalnızca hatalara bakar
  hece derle <dosya.hece> [-o çıktı]     .wasm dosyası üretir
  hece wat <dosya.hece>                  üretilen kodu okunur biçimde yazar

Seçenekler:
  --tohum <sayı>    rastgele sayılar her çalıştırmada aynı olsun
  --lang tr|en      iletilerin dili, varsayılan tr"#,
        r#"Usage:
  hece <file.hece>                       runs it
  hece denetle <file.hece>               only checks for errors
  hece derle <file.hece> [-o output]     writes a .wasm file
  hece wat <file.hece>                   prints the generated code

Options:
  --tohum <number>  same random numbers on every run
  --lang tr|en      language of the messages, tr by default"#;
    NeedsFileName:
        r#"-o bir dosya adı ister"#,
        r#"-o needs a file name"#;
    NeedsNumber:
        r#"--tohum bir sayı ister"#,
        r#"--tohum needs a number"#;
    BadLanguage:
        r#"--lang `tr` ya da `en` ister"#,
        r#"--lang needs `tr` or `en`"#;
    UnknownOption:
        r#"`{0}` diye bir seçenek yok.

{1}"#,
        r#"There is no option `{0}`.

{1}"#;
    OneFile:
        r#"Tek dosya verilebilir.

{0}"#,
        r#"Only one file can be given.

{0}"#;
    NoFile:
        r#"Dosya adı eksik.

{0}"#,
        r#"The file name is missing.

{0}"#;
    CannotRead:
        r#"{0} okunamadı: {1}"#,
        r#"Could not read {0}: {1}"#;
    CannotWrite:
        r#"{0} yazılamadı: {1}"#,
        r#"Could not write {0}: {1}"#;
}
