# Read the same evaluated path used by dotnet build, run and publish.
$projectPath = Join-Path $PSScriptRoot '..\hw-helper\HwHelper.csproj'
$resolvedCache = dotnet msbuild $projectPath -nologo -getProperty:SysoraCacheDir
if ($LASTEXITCODE -ne 0 -or !$resolvedCache -or $resolvedCache -is [array] -or
    ![IO.Path]::IsPathFullyQualified($resolvedCache) -or
    [IO.Path]::GetPathRoot($resolvedCache) -eq $resolvedCache) {
    throw 'Cannot resolve Sysora cache directory'
}
$resolvedCache
