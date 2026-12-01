use brace::Guid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AggregateUse {
    Auto,
    Always,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AggregatePeriodicity {
    Auto,
    Day,
    Month,
}

impl AggregatePeriodicity {
    pub fn code(self) -> u32 {
        match self {
            AggregatePeriodicity::Auto => 1,
            AggregatePeriodicity::Day => 2,
            AggregatePeriodicity::Month => 3,
        }
    }

    pub fn from_code(c: i64) -> Option<AggregatePeriodicity> {
        match c {
            1 => Some(AggregatePeriodicity::Auto),
            2 => Some(AggregatePeriodicity::Day),
            3 => Some(AggregatePeriodicity::Month),
            _ => None,
        }
    }

    pub fn from_xml(s: &str) -> Option<AggregatePeriodicity> {
        match s {
            "Auto" => Some(AggregatePeriodicity::Auto),
            "Day" => Some(AggregatePeriodicity::Day),
            "Month" => Some(AggregatePeriodicity::Month),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aggregate {
    pub id: Guid,
    pub use_: AggregateUse,
    pub periodicity: AggregatePeriodicity,
    pub dimensions: Vec<Guid>,
}
