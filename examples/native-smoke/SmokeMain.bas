Attribute VB_Name = "SmokeMain"
Option Explicit

Public Sub main()
    Dim counter As SmokeCounter
    Set counter = New SmokeCounter

    counter.Add 2
    counter.Add 3
    AssertEqual 5, counter.Value, "class methods"
    AssertEqual 9, SmokeMath.SumValues(4, 5), "cross-module function"
    counter.Reset
    AssertEqual 0, counter.Value, "class reset"

    Debug.Print "VBA Builder smoke: PASS"
    MsgBox "VBA Builder smoke: PASS", vbInformation
End Sub

Private Sub AssertEqual(ByVal expected As Long, ByVal actual As Long, ByVal testName As String)
    If actual <> expected Then
        Err.Raise vbObjectError + 701, "SmokeMain", testName & " failed"
    End If
End Sub
