@echo off
cd /d "%~dp0"
if not exist bin mkdir bin
"%windir%\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /target:winexe /optimize+ /codepage:65001 /r:System.Web.Extensions.dll /out:bin\QuotaLeaf.exe *.cs
