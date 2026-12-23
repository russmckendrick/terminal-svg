<#
.SYNOPSIS
  Signs files with the Certum certificate, and checks each signature.
  Run Connect-SimplySign.ps1 first.
.PARAMETER Path
  The files to sign.
.PARAMETER Thumbprint
  SHA-1 thumbprint of the certificate (defaults to CERTUM_CERT_SHA1).
#>
param(
    [Parameter(Mandatory)][string[]]$Path,
    [string]$Thumbprint = $env:CERTUM_CERT_SHA1
)
$ErrorActionPreference = "Stop"
foreach ($file in $Path) {
    signtool sign /sha1 $Thumbprint /fd SHA256 /tr http://time.certum.pl /td SHA256 $file
    if ($LASTEXITCODE -ne 0) { throw "signtool could not sign $file" }
    signtool verify /pa /v $file
    if ($LASTEXITCODE -ne 0) { throw "$file does not have a valid signature" }
}
