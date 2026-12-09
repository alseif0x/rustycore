//! Fail-closed C++ `Field` getters for startup catalog adapters.
//!
//! C++ `Field::GetUInt8`/`GetInt32`/... (Field.cpp) return 0 for SQL `NULL`
//! and otherwise run `PrimitiveResultValueConverter::GetNumericValue`
//! (FieldValueConverters.h): the value is read in the column's own width
//! (`MysqlTypeToFieldType`, QueryResult.cpp), `static_cast` to the requested
//! width and accepted only if casting it back reproduces the column value.
//! A value that does not round-trip reaches `LogTruncation`
//! (FieldValueConverter.cpp), which is an `ASSERT(false)` in every build: the
//! C++ server stops instead of loading a wrong value.
//!
//! sqlx instead rejects any signed/unsigned mismatch, and the former
//! `try_read(..).unwrap_or(0)` turned that rejection into a silent 0 (#1430,
//! #1436). These getters read the column at its MariaDB width, apply the C++
//! round-trip and return an error where C++ asserts, so the catalog load
//! fails closed with the field name instead of storing a default.
//!
//! They are deliberately **stricter than C++** for the column class: C++
//! decodes DECIMAL through its double converter and, over the text protocol,
//! parses numbers from strings and returns any column, including numeric and
//! DATE/TIME ones, through `GetString()` (DECIMAL to double at
//! QueryResult.cpp:169,185). Here a
//! numeric getter on a text/DECIMAL/DATE column and `GetString()` on a
//! non-text column are errors, because in these projections that only
//! happens when the SQL widened a column by accident (`COALESCE(uint,
//! literal)` is DECIMAL).

use anyhow::{Result, anyhow, bail};

/// One column value at the width MariaDB reports for it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum NativeFieldLikeCpp {
    Null,
    Int8(i8),
    UInt8(u8),
    Int16(i16),
    UInt16(u16),
    Int32(i32),
    UInt32(u32),
    Int64(i64),
    UInt64(u64),
    Float(f32),
    Double(f64),
    /// C++ `DatabaseFieldTypes::Binary`: CHAR/VARCHAR/TEXT columns.
    Text(String),
    /// Raw BINARY/VARBINARY/BLOB bytes (e.g., 16-byte binary `ObjectGuid`).
    Binary(Vec<u8>),
    /// DECIMAL, DATE, BIT, ...: C++ can read these (DECIMAL as double, any
    /// column as a string); these getters reject them, stricter than C++.
    Unsupported(String),
}

/// A C++ numeric `Field` getter width.
pub trait FieldNumberLikeCpp: Copy + Default {
    const GETTER: &'static str;

    /// `GetNumericValue`: `static_cast` plus the round-trip check. `None` is
    /// a truncation that C++ asserts on, or a non-numeric column that these
    /// getters reject (stricter than C++).
    fn cast_like_cpp(native: &NativeFieldLikeCpp) -> Option<Self>;
}

macro_rules! round_trip_like_cpp {
    ($source:expr, $database:ty, $target:ty) => {{
        let source: $database = $source;
        let result = source as $target;
        #[allow(clippy::float_cmp)]
        let exact = (result as $database) == source;
        exact.then_some(result)
    }};
}

macro_rules! field_number_like_cpp {
    ($($target:ty => $getter:literal),* $(,)?) => {$(
        impl FieldNumberLikeCpp for $target {
            const GETTER: &'static str = $getter;

            #[allow(
                clippy::cast_lossless,
                clippy::cast_possible_truncation,
                clippy::cast_possible_wrap,
                clippy::cast_precision_loss,
                clippy::cast_sign_loss,
                clippy::unnecessary_cast
            )]
            fn cast_like_cpp(native: &NativeFieldLikeCpp) -> Option<Self> {
                match *native {
                    NativeFieldLikeCpp::Int8(value) => round_trip_like_cpp!(value, i8, $target),
                    NativeFieldLikeCpp::UInt8(value) => round_trip_like_cpp!(value, u8, $target),
                    NativeFieldLikeCpp::Int16(value) => round_trip_like_cpp!(value, i16, $target),
                    NativeFieldLikeCpp::UInt16(value) => round_trip_like_cpp!(value, u16, $target),
                    NativeFieldLikeCpp::Int32(value) => round_trip_like_cpp!(value, i32, $target),
                    NativeFieldLikeCpp::UInt32(value) => round_trip_like_cpp!(value, u32, $target),
                    NativeFieldLikeCpp::Int64(value) => round_trip_like_cpp!(value, i64, $target),
                    NativeFieldLikeCpp::UInt64(value) => round_trip_like_cpp!(value, u64, $target),
                    NativeFieldLikeCpp::Float(value) => round_trip_like_cpp!(value, f32, $target),
                    NativeFieldLikeCpp::Double(value) => round_trip_like_cpp!(value, f64, $target),
                    NativeFieldLikeCpp::Null
                    | NativeFieldLikeCpp::Text(_)
                    | NativeFieldLikeCpp::Binary(_)
                    | NativeFieldLikeCpp::Unsupported(_) => None,
                }
            }
        }
    )*};
}

field_number_like_cpp!(
    u8 => "Field::GetUInt8",
    i8 => "Field::GetInt8",
    u16 => "Field::GetUInt16",
    i16 => "Field::GetInt16",
    u32 => "Field::GetUInt32",
    i32 => "Field::GetInt32",
    u64 => "Field::GetUInt64",
    i64 => "Field::GetInt64",
    f32 => "Field::GetFloat",
    f64 => "Field::GetDouble",
);

/// A result row whose columns can be read at their MariaDB width.
pub trait FieldRowLikeCpp {
    fn native_field_like_cpp(&self, column: usize) -> Result<NativeFieldLikeCpp>;

    /// C++ `Field::GetUInt32()` & co.: `NULL` is 0, a truncation is an error
    /// (C++ asserts), a non-numeric column is an error (stricter than C++).
    fn get_like_cpp<T: FieldNumberLikeCpp>(&self, column: usize, field: &str) -> Result<T> {
        Ok(self
            .get_nullable_like_cpp(column, field)?
            .unwrap_or_default())
    }

    /// `IsNull()` followed by the numeric getter, for nullable LEFT JOIN columns.
    fn get_nullable_like_cpp<T: FieldNumberLikeCpp>(
        &self,
        column: usize,
        field: &str,
    ) -> Result<Option<T>> {
        let native = self.native_field_like_cpp(column)?;
        if native == NativeFieldLikeCpp::Null {
            return Ok(None);
        }
        if matches!(
            native,
            NativeFieldLikeCpp::Text(_)
                | NativeFieldLikeCpp::Binary(_)
                | NativeFieldLikeCpp::Unsupported(_)
        ) {
            bail!(
                "{} on {field} (column {column}) holding {native:?} is not a numeric column (rejected, stricter than C++)",
                T::GETTER
            );
        }
        T::cast_like_cpp(&native).map(Some).ok_or_else(|| {
            anyhow!(
                "{} on {field} (column {column}) holding {native:?} would truncate the value (C++ LogTruncation)",
                T::GETTER
            )
        })
    }

    /// C++ `Field::GetBool()`: `GetUInt8() == 1`.
    fn get_bool_like_cpp(&self, column: usize, field: &str) -> Result<bool> {
        Ok(self.get_like_cpp::<u8>(column, field)? == 1)
    }

    /// `IsNull()` followed by `GetBool()`.
    fn get_nullable_bool_like_cpp(&self, column: usize, field: &str) -> Result<Option<bool>> {
        Ok(self
            .get_nullable_like_cpp::<u8>(column, field)?
            .map(|value| value == 1))
    }

    /// C++ `Field::GetString()`: `NULL` is empty. A non-text column is an
    /// error, stricter than C++, which returns its text-protocol string.
    fn get_string_like_cpp(&self, column: usize, field: &str) -> Result<String> {
        Ok(self
            .get_nullable_string_like_cpp(column, field)?
            .unwrap_or_default())
    }

    /// `IsNull()` followed by `GetString()`, for nullable text columns.
    fn get_nullable_string_like_cpp(&self, column: usize, field: &str) -> Result<Option<String>> {
        match self.native_field_like_cpp(column)? {
            NativeFieldLikeCpp::Null => Ok(None),
            NativeFieldLikeCpp::Text(text) => Ok(Some(text)),
            NativeFieldLikeCpp::Binary(bytes) => {
                Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
            }
            native => bail!(
                "Field::GetString on {field} (column {column}) holding {native:?} is not a string column (rejected, stricter than C++)"
            ),
        }
    }

    /// C++ `Field::GetBinary()`: `NULL` is empty; preserves raw non-UTF-8 bytes.
    fn get_bytes_like_cpp(&self, column: usize, field: &str) -> Result<Vec<u8>> {
        match self.native_field_like_cpp(column)? {
            NativeFieldLikeCpp::Null => Ok(Vec::new()),
            NativeFieldLikeCpp::Binary(bytes) => Ok(bytes),
            NativeFieldLikeCpp::Text(text) => Ok(text.into_bytes()),
            native => bail!(
                "Field::GetBinary on {field} (column {column}) holding {native:?} is not a binary column (rejected, stricter than C++)"
            ),
        }
    }
}

/// The C++ `MysqlTypeToFieldType` width (QueryResult.cpp) of a sqlx column
/// type name; text columns are read with `GetString()`, binary/blob columns
/// keep raw bytes for `GetBinary()` and losslessly convert when read as text.
pub(crate) fn native_width_like_cpp(type_name: &str) -> NativeWidthLikeCpp {
    match type_name {
        "TINYINT UNSIGNED" => NativeWidthLikeCpp::UInt8,
        "TINYINT" => NativeWidthLikeCpp::Int8,
        // sqlx names every TINYINT(1) BOOLEAN, signed or not.
        "BOOLEAN" => NativeWidthLikeCpp::Boolean,
        "SMALLINT UNSIGNED" => NativeWidthLikeCpp::UInt16,
        "SMALLINT" => NativeWidthLikeCpp::Int16,
        "INT UNSIGNED" | "MEDIUMINT UNSIGNED" => NativeWidthLikeCpp::UInt32,
        "INT" | "MEDIUMINT" => NativeWidthLikeCpp::Int32,
        "BIGINT UNSIGNED" => NativeWidthLikeCpp::UInt64,
        "BIGINT" => NativeWidthLikeCpp::Int64,
        "FLOAT" => NativeWidthLikeCpp::Float,
        "DOUBLE" => NativeWidthLikeCpp::Double,
        "CHAR" | "VARCHAR" | "ENUM" | "TINYTEXT" | "TEXT" | "MEDIUMTEXT" | "LONGTEXT" => {
            NativeWidthLikeCpp::Text
        }
        "BINARY" | "VARBINARY" | "TINYBLOB" | "BLOB" | "MEDIUMBLOB" | "LONGBLOB" => {
            NativeWidthLikeCpp::Binary
        }
        _ => NativeWidthLikeCpp::Unsupported,
    }
}

/// How a column is decoded before a C++ getter converts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NativeWidthLikeCpp {
    Int8,
    UInt8,
    Boolean,
    Int16,
    UInt16,
    Int32,
    UInt32,
    Int64,
    UInt64,
    Float,
    Double,
    Text,
    Binary,
    Unsupported,
}

/// A column the result does not have.
pub(crate) fn missing_column_error_like_cpp(column: usize, field_count: usize) -> anyhow::Error {
    anyhow!("column {column} is outside the {field_count}-column result")
}

/// A column whose reported type could not be decoded at that width.
pub(crate) fn undecodable_column_error_like_cpp(column: usize, type_name: &str) -> anyhow::Error {
    anyhow!("column {column} ({type_name}) could not be decoded")
}

/// Prefix a row-mapper error with the table and row index.
pub(crate) fn row_error_like_cpp(table: &str, row: usize, error: &anyhow::Error) -> anyhow::Error {
    anyhow!("{table} row {row}: {error}")
}

/// A decoded result row: each cell is exactly what MariaDB reports for that
/// column (width, signedness, `NULL`), so row mappers are schema-free testable.
impl FieldRowLikeCpp for [NativeFieldLikeCpp] {
    fn native_field_like_cpp(&self, column: usize) -> Result<NativeFieldLikeCpp> {
        self.get(column)
            .cloned()
            .ok_or_else(|| anyhow!("column {column} is outside the {}-column row", self.len()))
    }
}

#[cfg(test)]
mod tests {
    use super::NativeFieldLikeCpp as Native;
    use super::*;

    #[test]
    fn unsigned_columns_reach_cpp_getters_of_any_signedness() {
        // creature_template.type / Classification: TINYINT UNSIGNED.
        assert_eq!(u8::cast_like_cpp(&Native::UInt8(7)), Some(7));
        assert_eq!(i32::cast_like_cpp(&Native::UInt8(4)), Some(4));
        // KillCredit1/movementId: INT UNSIGNED read through GetUInt32.
        assert_eq!(
            u32::cast_like_cpp(&Native::UInt32(4_000_000_000)),
            Some(4_000_000_000)
        );
        // C++ `static_cast<int32>(uint32)` keeps the bits when the round
        // trip through the column width reproduces the value.
        assert_eq!(i32::cast_like_cpp(&Native::UInt32(u32::MAX)), Some(-1));
    }

    #[test]
    fn signed_columns_keep_cpp_bit_casts_and_reject_truncation() {
        // gameobject_template.Data0..34 is INT; C++ reads it with GetUInt32.
        assert_eq!(u32::cast_like_cpp(&Native::Int32(-1)), Some(u32::MAX));
        assert_eq!(u32::cast_like_cpp(&Native::Int32(2278)), Some(2278));
        // creature_template_difficulty.MinLevel is TINYINT; GetUInt8.
        assert_eq!(u8::cast_like_cpp(&Native::Int8(75)), Some(75));
        assert_eq!(u8::cast_like_cpp(&Native::Int8(-1)), Some(u8::MAX));
        // A value that does not fit the getter width does not round-trip:
        // C++ `LogTruncation` asserts.
        assert_eq!(u8::cast_like_cpp(&Native::Int32(2)), Some(2));
        assert_eq!(u8::cast_like_cpp(&Native::Int32(300)), None);
        assert_eq!(u16::cast_like_cpp(&Native::UInt32(70_000)), None);
        assert_eq!(u32::cast_like_cpp(&Native::Int64(-1)), None);
    }

    #[test]
    fn float_columns_round_trip_like_cpp() {
        assert_eq!(f32::cast_like_cpp(&Native::Float(1.5)), Some(1.5));
        assert_eq!(f32::cast_like_cpp(&Native::Double(0.5)), Some(0.5));
        assert_eq!(f32::cast_like_cpp(&Native::Double(0.1)), None);
        assert_eq!(u32::cast_like_cpp(&Native::Float(1.5)), None);
        assert_eq!(f32::cast_like_cpp(&Native::Float(f32::NAN)), None);
    }

    #[test]
    fn null_reads_like_cpp_and_text_or_decimal_columns_are_rejected_stricter_than_cpp() {
        let row = [
            Native::Null,
            Native::Text("Hogger".into()),
            Native::Unsupported("DECIMAL".into()),
            Native::UInt8(1),
            Native::UInt8(2),
        ];
        let row = &row[..];
        assert_eq!(row.get_like_cpp::<u32>(0, "null").unwrap(), 0);
        assert_eq!(row.get_nullable_like_cpp::<u8>(0, "null").unwrap(), None);
        assert_eq!(row.get_string_like_cpp(0, "null").unwrap(), "");
        assert_eq!(row.get_string_like_cpp(1, "name").unwrap(), "Hogger");
        assert!(row.get_like_cpp::<u32>(1, "name").is_err());
        let error = row
            .get_like_cpp::<u8>(2, "COALESCE(ctm.Ground, 1)")
            .unwrap_err();
        assert!(error.to_string().contains("Field::GetUInt8"), "{error}");
        assert!(error.to_string().contains("stricter than C++"), "{error}");
        assert!(
            error.to_string().contains("COALESCE(ctm.Ground, 1)"),
            "{error}"
        );
        assert!(row.get_string_like_cpp(3, "flag").is_err());
        // GetBool is `GetUInt8() == 1`.
        assert!(row.get_bool_like_cpp(3, "flag").unwrap());
        assert!(!row.get_bool_like_cpp(4, "flag").unwrap());
        assert!(row.get_like_cpp::<u8>(5, "missing").is_err());
    }

    #[test]
    fn binary_and_nullable_string_getters_decode_and_fail_closed_like_cpp() {
        let row = [
            Native::Null,
            Native::Binary(vec![0xDE, 0xAD, 0xBE, 0xEF]),
            Native::Text("hello".into()),
            Native::Binary(b"blob-text".to_vec()),
            Native::UInt32(42),
        ];
        let row = &row[..];
        assert_eq!(row.get_nullable_string_like_cpp(0, "null").unwrap(), None);
        assert_eq!(
            row.get_nullable_string_like_cpp(2, "text").unwrap(),
            Some("hello".into())
        );
        assert_eq!(
            row.get_nullable_string_like_cpp(3, "blob_text").unwrap(),
            Some("blob-text".into())
        );
        assert!(row.get_nullable_string_like_cpp(4, "int").is_err());

        assert_eq!(row.get_bytes_like_cpp(0, "null").unwrap(), Vec::<u8>::new());
        assert_eq!(
            row.get_bytes_like_cpp(1, "bin").unwrap(),
            vec![0xDE, 0xAD, 0xBE, 0xEF]
        );
        assert_eq!(
            row.get_bytes_like_cpp(2, "text").unwrap(),
            b"hello".to_vec()
        );
        assert!(row.get_bytes_like_cpp(4, "int").is_err());
    }
}
