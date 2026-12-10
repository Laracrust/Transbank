//! Transaction, response, and child-detail DTOs returned by Webpay and Oneclick services.

pub mod detail;
pub mod response;
pub mod transaction;
pub mod transaction_detailed;

pub use detail::Detail;
pub use response::Response;
pub use transaction::Transaction;
pub use transaction_detailed::TransactionDetailed;
