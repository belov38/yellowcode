#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgKind {
    None,
    Const,
    Var,
    Local,
    Addr,
    Line,
    Count,
    Method,
    Label,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StackEffect {
    pub pops: i8,
    pub pushes: i8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpInfo {
    pub code: u16,
    pub name: &'static str,
    pub arg: ArgKind,
    pub stack: StackEffect,
    pub confirmed_by: &'static [&'static str],
}

impl OpInfo {
    pub fn consumes_argc(&self) -> bool {
        matches!(self.code, 19 | 20 | 21 | 51 | 103 | 104)
    }

    pub fn stack_at(&self, arg: i64, argc: Option<i64>) -> Option<(usize, usize)> {
        let pushes = usize::try_from(self.stack.pushes).ok()?;
        let pops = match self.stack.pops {
            -1 => {
                let n = match self.code {
                    47 => arg,
                    20 | 21 => argc?.checked_add(1)?,
                    _ if self.consumes_argc() => argc?,
                    _ => return None,
                };
                usize::try_from(n).ok()?
            }
            n => usize::try_from(n).ok()?,
        };
        Some((pops, pushes))
    }
}

const fn op(
    code: u16,
    name: &'static str,
    arg: ArgKind,
    (pops, pushes): (i8, i8),
    confirmed_by: &'static [&'static str],
) -> OpInfo {
    OpInfo {
        code,
        name,
        arg,
        stack: StackEffect { pops, pushes },
        confirmed_by,
    }
}

use ArgKind as A;

const VAR: i8 = -1;

const S1: &str = "S1Expr";
const S2: &str = "S2Control";
const S3: &str = "S3Proc";
const S4: &str = "S4Try";
const S6: &str = "S6Empty";
const VALUES: &str = "ops/OpsValues";
const ARITH: &str = "ops/OpsArith";
const COMPARE: &str = "ops/OpsCompare";
const LOGIC: &str = "ops/OpsLogic";
const CALLS: &str = "ops/OpsCalls";
const NEW: &str = "ops/OpsNew";
const IF: &str = "ops/OpsIf";
const WHILE: &str = "ops/OpsWhile";
const FOR: &str = "ops/OpsFor";
const FOR_EACH: &str = "ops/OpsForEach";
const TRY: &str = "ops/OpsTry";
const GOTO: &str = "ops/OpsGoto";
const GOTO_ORDER: &str = "ops/OpsGotoOrder";
const RETURN: &str = "ops/OpsReturn";
const EXEC: &str = "ops/OpsExec";
const STR: &str = "ops/OpsStrFuncs";
const NUM: &str = "ops/OpsNumFuncs";
const DATE: &str = "ops/OpsDateFuncs";
const HANDLERS: &str = "ops/OpsHandlers";
const OBJ_HANDLERS: &str = "ops/OpsObjHandlers";
const MATH: &str = "ops/OpsMath";
const ASYNC: &str = "ops/OpsAsync";
const ASYNC_MORE: &str = "ops/OpsAsyncMore";

static OPS: &[OpInfo] = &[
    op(1, "line", A::Line, (0, 0), &[S1, S2, VALUES]),
    op(2, "gvar", A::Var, (0, 1), &[S1, VALUES]),
    op(3, "local", A::Local, (0, 1), &[S1, S3, VALUES]),
    op(4, "const", A::Const, (0, 1), &[S1, VALUES]),
    op(5, "result", A::None, (0, 1), &[CALLS, ASYNC]),
    op(6, "false", A::None, (0, 1), &[VALUES]),
    op(7, "true", A::None, (0, 1), &[S1, VALUES]),
    op(8, "undef", A::None, (0, 1), &[S1, VALUES]),
    op(9, "null", A::None, (0, 1), &[S1, VALUES]),
    op(10, "noarg", A::None, (0, 1), &[S3, VALUES, CALLS]),
    op(12, "prop", A::Const, (1, 1), &[S1, VALUES]),
    op(13, "index", A::None, (2, 1), &[S3, VALUES]),
    op(14, "iter", A::None, (1, 1), &[FOR_EACH]),
    op(15, "next", A::None, (1, 1), &[FOR_EACH]),
    op(16, "assign", A::None, (2, 0), &[S1, S2, VALUES]),
    op(17, "setres", A::None, (1, 0), &[RETURN, ASYNC]),
    op(18, "argc", A::Count, (0, 0), &[S2, S3, CALLS]),
    op(19, "call", A::Method, (VAR, 0), &[S2, S3, CALLS]),
    op(20, "mcall", A::Const, (VAR, 0), &[S3, CALLS]),
    op(21, "mcallf", A::Const, (VAR, 0), &[S3, CALLS]),
    op(22, "end", A::None, (0, 0), &[S6, RETURN]),
    op(23, "neg", A::None, (1, 1), &[S1, ARITH]),
    op(24, "add", A::None, (2, 1), &[S1, ARITH]),
    op(25, "sub", A::None, (2, 1), &[S1, ARITH]),
    op(26, "mul", A::None, (2, 1), &[S1, ARITH]),
    op(27, "div", A::None, (2, 1), &[S1, ARITH]),
    op(28, "mod", A::None, (2, 1), &[S1, ARITH]),
    op(29, "not", A::None, (1, 1), &[S1, LOGIC]),
    op(30, "and", A::Addr, (1, 0), &[S1, LOGIC]),
    op(31, "or", A::Addr, (1, 0), &[S1, LOGIC]),
    op(33, "eq", A::None, (2, 1), &[S2, COMPARE]),
    op(34, "ne", A::None, (2, 1), &[S1, COMPARE]),
    op(35, "gt", A::None, (2, 1), &[S2, COMPARE]),
    op(36, "lt", A::None, (2, 1), &[S2, COMPARE]),
    op(37, "ge", A::None, (2, 1), &[S1, COMPARE]),
    op(38, "le", A::None, (2, 1), &[COMPARE]),
    op(39, "jmp", A::Addr, (0, 0), &[S2, IF, WHILE]),
    op(40, "jz", A::Addr, (1, 0), &[S2, IF, WHILE]),
    op(42, "goto", A::Label, (0, 0), &[GOTO, GOTO_ORDER]),
    op(43, "inc", A::None, (1, 0), &[FOR]),
    op(44, "try", A::Addr, (0, 0), &[S4, TRY]),
    op(45, "leave", A::Count, (0, 0), &[TRY, RETURN]),
    op(46, "endtry", A::None, (0, 0), &[TRY]),
    op(47, "raise", A::Count, (VAR, 0), &[S4, TRY]),
    op(48, "loop", A::None, (0, 0), &[FOR, FOR_EACH]),
    op(49, "slot", A::None, (0, 1), &[FOR, FOR_EACH]),
    op(50, "endloop", A::Count, (0, 0), &[FOR, FOR_EACH]),
    op(51, "new", A::Const, (VAR, 1), &[S1, S3, NEW]),
    op(52, "exec", A::None, (1, 0), &[S4, EXEC]),
    op(53, "strlen", A::None, (1, 1), &[S3, STR]),
    op(54, "triml", A::None, (1, 1), &[STR]),
    op(55, "trimr", A::None, (1, 1), &[STR]),
    op(56, "trimall", A::None, (1, 1), &[STR]),
    op(57, "left", A::None, (2, 1), &[STR]),
    op(58, "right", A::None, (2, 1), &[STR]),
    op(59, "mid", A::None, (3, 1), &[STR]),
    op(60, "find", A::None, (2, 1), &[STR]),
    op(61, "upper", A::None, (1, 1), &[STR]),
    op(62, "lower", A::None, (1, 1), &[STR]),
    op(63, "char", A::None, (1, 1), &[STR]),
    op(64, "charcode", A::None, (2, 1), &[STR]),
    op(65, "isblank", A::None, (1, 1), &[STR]),
    op(66, "int", A::None, (1, 1), &[NUM]),
    op(67, "round", A::None, (2, 1), &[NUM]),
    op(68, "roundmode", A::None, (3, 1), &[NUM]),
    op(69, "bool", A::None, (1, 1), &[S1, LOGIC, NUM]),
    op(70, "number", A::None, (1, 1), &[NUM]),
    op(71, "string", A::None, (1, 1), &[NUM]),
    op(72, "datestr", A::None, (1, 1), &[DATE]),
    op(73, "date3", A::None, (3, 1), &[DATE]),
    op(74, "date6", A::None, (6, 1), &[DATE]),
    op(75, "addmonth", A::None, (2, 1), &[DATE]),
    op(76, "begmonth", A::None, (1, 1), &[DATE]),
    op(77, "endmonth", A::None, (1, 1), &[DATE]),
    op(78, "begquarter", A::None, (1, 1), &[DATE]),
    op(79, "endquarter", A::None, (1, 1), &[DATE]),
    op(80, "begyear", A::None, (1, 1), &[DATE]),
    op(81, "endyear", A::None, (1, 1), &[DATE]),
    op(82, "year", A::None, (1, 1), &[DATE]),
    op(83, "month", A::None, (1, 1), &[DATE]),
    op(84, "day", A::None, (1, 1), &[DATE]),
    op(85, "hour", A::None, (1, 1), &[DATE]),
    op(86, "minute", A::None, (1, 1), &[DATE]),
    op(87, "second", A::None, (1, 1), &[DATE]),
    op(88, "dayofyear", A::None, (1, 1), &[DATE]),
    op(89, "weekofyear", A::None, (1, 1), &[DATE]),
    op(90, "weekday", A::None, (1, 1), &[DATE]),
    op(91, "begweek", A::None, (1, 1), &[DATE]),
    op(92, "endweek", A::None, (1, 1), &[DATE]),
    op(93, "begday", A::None, (1, 1), &[DATE]),
    op(94, "endday", A::None, (1, 1), &[DATE]),
    op(95, "beghour", A::None, (1, 1), &[DATE]),
    op(96, "endhour", A::None, (1, 1), &[DATE]),
    op(97, "begminute", A::None, (1, 1), &[DATE]),
    op(98, "endminute", A::None, (1, 1), &[DATE]),
    op(99, "curdate", A::None, (0, 1), &[DATE]),
    op(100, "replace", A::None, (3, 1), &[STR]),
    op(101, "linecount", A::None, (1, 1), &[STR]),
    op(102, "getline", A::None, (2, 1), &[STR]),
    op(103, "min", A::None, (VAR, 1), &[NUM]),
    op(104, "max", A::None, (VAR, 1), &[S3, NUM]),
    op(105, "occurs", A::None, (2, 1), &[STR]),
    op(106, "errdesc", A::None, (0, 1), &[S4, TRY]),
    op(107, "typeof", A::None, (1, 1), &[NUM]),
    op(108, "type", A::None, (1, 1), &[NUM]),
    op(109, "eval", A::None, (1, 1), &[S4, EXEC]),
    op(110, "format", A::None, (2, 1), &[S1, NUM]),
    op(111, "newdyn", A::None, (2, 1), &[NEW]),
    op(112, "acos", A::None, (1, 1), &[MATH]),
    op(113, "asin", A::None, (1, 1), &[MATH]),
    op(114, "atan", A::None, (1, 1), &[MATH]),
    op(115, "cos", A::None, (1, 1), &[MATH]),
    op(116, "exp", A::None, (1, 1), &[MATH]),
    op(117, "log", A::None, (1, 1), &[MATH]),
    op(118, "log10", A::None, (1, 1), &[MATH]),
    op(119, "pow", A::None, (2, 1), &[MATH]),
    op(120, "sin", A::None, (1, 1), &[MATH]),
    op(121, "sqrt", A::None, (1, 1), &[MATH]),
    op(122, "tan", A::None, (1, 1), &[MATH]),
    op(123, "addhandler", A::Method, (2, 0), &[S4, HANDLERS]),
    op(124, "addhandlerm", A::None, (4, 0), &[OBJ_HANDLERS]),
    op(125, "removehandler", A::Method, (2, 0), &[S4, HANDLERS]),
    op(126, "removehandlerm", A::None, (4, 0), &[OBJ_HANDLERS]),
    op(127, "title", A::None, (1, 1), &[STR]),
    op(128, "errinfo", A::None, (0, 1), &[TRY]),
    op(129, "await", A::None, (0, 0), &[ASYNC, ASYNC_MORE]),
];

pub fn op_info(code: u16) -> Option<&'static OpInfo> {
    OPS.binary_search_by_key(&code, |o| o.code)
        .ok()
        .and_then(|i| OPS.get(i))
}

pub fn all_ops() -> &'static [OpInfo] {
    OPS
}
