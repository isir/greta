@cd /d %~dp0
@call conda activate py310_azuretts
@set PYTHONIOENCODING=utf-8
@python -u azuretts_server.py
