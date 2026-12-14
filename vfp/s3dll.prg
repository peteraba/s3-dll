* s3dll.prg - Visual FoxPro 9 wrappers for s3dll.dll
* Usage:  SET PROCEDURE TO s3dll.prg ADDITIVE
*         S3Init("C:\MyApp\s3dll.dll")
* Every function returns a string. A failure starts with "ERROR: ".

PROCEDURE S3Init(tcDllPath)
	DECLARE STRING S3Upload IN (tcDllPath) STRING cLocalPath, STRING cDescription, ;
		STRING cCategory, STRING cSubcategory, STRING cCredentials
	DECLARE STRING S3List IN (tcDllPath) STRING cCategory, STRING cSubcategory, STRING cCredentials
	DECLARE STRING S3Download IN (tcDllPath) STRING cDocumentPath, STRING cTargetDir, STRING cCredentials
	DECLARE STRING S3Delete IN (tcDllPath) STRING cDocumentPath, STRING cCredentials
ENDPROC

* Returns .T. if a result from the DLL is an error.
FUNCTION S3IsError(tcResult)
	RETURN LEFT(tcResult, 7) == "ERROR: "
ENDFUNC

* CHR(0) is a safe placeholder: the DLL never returns it.
* Reverses the escaping in a LIST description: \t = tab, \n = new line, \\ = backslash.
FUNCTION S3Unescape(tcText)
	LOCAL lcText
	lcText = STRTRAN(tcText, "\\", CHR(0))
	lcText = STRTRAN(lcText, "\t", CHR(9))
	lcText = STRTRAN(lcText, "\n", CHR(13) + CHR(10))
	RETURN STRTRAN(lcText, CHR(0), "\")
ENDFUNC

* Calls S3List and fills cursor tcAlias (path, uploaded, size, descr).
* Returns "OK" or the "ERROR: ..." text.
FUNCTION S3ListCursor(tcCategory, tcSubcategory, tcCredentials, tcAlias)
	LOCAL lcResult, lnRows, lnI, lcTs, laRows[1], laCols[1]
	lcResult = S3List(tcCategory, tcSubcategory, tcCredentials)
	IF S3IsError(lcResult)
		RETURN lcResult
	ENDIF
	IF USED(tcAlias)
		USE IN (tcAlias)
	ENDIF
	CREATE CURSOR (tcAlias) (path M, uploaded T, size N(15), descr M)
	lnRows = ALINES(laRows, lcResult, 4, CHR(13) + CHR(10))
	FOR lnI = 1 TO lnRows
		* Flag 2 keeps the last field when it is empty (no description).
		IF ALINES(laCols, laRows[lnI], 2, CHR(9)) = 4
			* DATETIME() instead of CTOT(): works with any SET DATE and with SET STRICTDATE TO 2.
			lcTs = laCols[2]
			INSERT INTO (tcAlias) (path, uploaded, size, descr) VALUES ;
				(laCols[1], DATETIME(VAL(LEFT(lcTs, 4)), VAL(SUBSTR(lcTs, 6, 2)), VAL(SUBSTR(lcTs, 9, 2)), ;
				VAL(SUBSTR(lcTs, 12, 2)), VAL(SUBSTR(lcTs, 15, 2)), VAL(SUBSTR(lcTs, 18, 2))), ;
				VAL(laCols[3]), S3Unescape(laCols[4]))
		ENDIF
	ENDFOR
	GO TOP IN (tcAlias)
	RETURN "OK"
ENDFUNC
