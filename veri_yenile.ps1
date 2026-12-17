param(
    [string]$Year = "2026"
)

Write-Host "=================================================================" -ForegroundColor Cyan
Write-Host " [TEK KOMUT] $Year Yili: Once Indirme, Sonra Kontrol, Sonra Degistirme" -ForegroundColor Cyan
Write-Host "=================================================================" -ForegroundColor Cyan

docker compose -f docker-compose.dev.yml exec backend python scraper/scraper.py $Year
