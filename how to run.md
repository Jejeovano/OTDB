cd ..\frontend
npm run dev

cd ..\backend
cargo run

Alternative: Single-Server Mode (Serve Built Frontend from Backend)
Since npm run build already generated frontend/dist, you can serve both the API and UI directly from port 8080:
powershell
cd D:\Mine\OTDB\backend
cargo run
Then open http://localhost:8080 (by default config.rs looks for ../frontend/dist when run from D:\Mine\OTDB\backend).