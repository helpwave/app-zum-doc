import {
  encodeIdentificationQr,
  hasIdentification,
  identificationFromProfile,
  parseIdentificationQr,
  suggestedPatientsForIdentification,
} from './identification'

describe('identification', () => {
  it('requires personal information or a patient code', () => {
    expect(hasIdentification(undefined)).toBe(false)
    expect(hasIdentification({})).toBe(false)
    expect(hasIdentification({ patientCode: '  ' })).toBe(false)
    expect(hasIdentification({ patientCode: 'AB12CD34' })).toBe(true)
    expect(hasIdentification({
      personalInformation: {
        firstName: 'Ada',
        lastName: 'Berger',
        birthDate: new Date('1984-03-12T00:00:00.000Z'),
      },
    })).toBe(true)
  })

  it('builds identification from a profile and optional code', () => {
    const identification = identificationFromProfile({
      firstName: ' Ada ',
      lastName: ' Berger ',
      dateOfBirth: new Date('1984-03-12T00:00:00.000Z'),
    }, ' ab12 ')
    expect(identification.personalInformation?.firstName).toBe('Ada')
    expect(identification.patientCode).toBe('ab12')
  })

  it('parses a doctor identification QR payload', () => {
    const encoded = encodeIdentificationQr({
      type: 'identified',
      doctorId: 'practice-1',
      patientCode: 'CODE1234',
    })
    expect(parseIdentificationQr(encoded)).toEqual({
      type: 'identified',
      doctorId: 'practice-1',
      patientCode: 'CODE1234',
    })
    expect(parseIdentificationQr('not-json')).toBeNull()
  })

  it('parses a simple doctor QR payload', () => {
    const encoded = encodeIdentificationQr({
      type: 'simple',
      doctorId: 'practice-1',
    })
    expect(parseIdentificationQr(encoded)).toEqual({
      type: 'simple',
      doctorId: 'practice-1',
    })
    expect(parseIdentificationQr(JSON.stringify({
      doctorId: 'practice-1',
      patientCode: 'CODE1234',
    }))).toBeNull()
  })

  it('suggests at most five patients that match a name', () => {
    const patients = [
      { id: '1', firstName: 'Ada', lastName: 'Berger' },
      { id: '2', firstName: 'Jonas', lastName: 'Wellermann' },
      { id: '3', firstName: 'Mia', lastName: 'Berger' },
      { id: '4', firstName: 'Berger', lastName: 'Klein' },
      { id: '5', firstName: 'Ada', lastName: 'Sommer' },
      { id: '6', firstName: 'Lena', lastName: 'Adlerberger' },
      { id: '7', firstName: 'Tom', lastName: 'Klein' },
    ]
    const suggestions = suggestedPatientsForIdentification(patients, {
      firstName: 'Ada',
      lastName: 'Berger',
      birthDate: new Date('1984-03-12T00:00:00.000Z'),
    })
    expect(suggestions.map((patient) => patient.id)).toEqual(['1', '3', '5', '4', '6'])
  })
})
