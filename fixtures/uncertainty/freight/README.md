# Freight junction

A guided crate can move east to rail, west to air freight or north to a courier. Two independently guided locks project into the departure area. Either can be cleared first. The dispatch interlock requires both locks to be seated at their stops before any routing press. Each ram pushes by contact and retracts. The crate travels 18 mm to its selected buffer and each lock moves 24 mm. A 1.5 mm command overrun loads each stop so the contact force and position can be checked together.

Rail is the original booking. After the first lock clears and the ram returns, one dispatch update arrives.

- The rail route closes and the shipment must go by air. Clear the other lock and press west. The courier remains available but misses the booking.
- The air route closes and a local courier takes priority. Clear the other lock and press north. The original rail route remains available but misses the revised booking.

A wrong dispatch uses the only crate. There is no return press. A failed force or travel check means the physical transfer was unverified. With the shipment omitted both lock releases still work, but dispatch is impossible.
